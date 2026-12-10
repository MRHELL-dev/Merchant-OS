use desktop_lib::cloud::config::CloudConfig;
use desktop_lib::cloud::db::CloudDatabaseManager;
use desktop_lib::cloud::server::CloudHttpServer;
use std::io::{IsTerminal, Write};
use std::sync::Arc;

fn main() {
    let args: Vec<String> = std::env::args().collect();

    if args.iter().any(|a| a == "--help" || a == "-h") {
        println!("Merchant OS Cloud Service — Production Infrastructure");
        println!();
        println!("USAGE:");
        println!("  merchant-os-cloud [OPTIONS]");
        println!();
        println!("OPTIONS:");
        println!("  --migrate        Run database migrations and exit");
        println!("  --bootstrap-admin <USERNAME>");
        println!("                   Bootstrap initial platform administrator and exit.");
        println!("                   Requires a one-time setup secret (min 32 chars) provided via");
        println!("                   --setup-secret-stdin or interactive terminal prompt.");
        println!("                   Environment-variable setup secret acceptance is strictly prohibited.");
        println!("                   Password (min 14 chars) can be supplied via --password-stdin,");
        println!("                   MERCHANT_OS_BOOTSTRAP_ADMIN_PASSWORD environment variable,");
        println!("                   or interactive terminal prompt.");
        println!("                   Full name can be specified via optional --full-name <NAME>");
        println!("                   (defaults to 'Platform Administrator').");
        println!("  --full-name <NAME>");
        println!("                   Optional full name for bootstrapped administrator");
        println!("  --setup-secret-stdin");
        println!("                   Read one-time setup secret from standard input");
        println!("  --password-stdin Read administrator password from standard input");
        println!("  --enroll-admin-totp <USERNAME>");
        println!("                   One-time out-of-band initial TOTP MFA enrollment for the");
        println!("                   bootstrapped platform administrator. Requires password");
        println!("                   verification and 6-digit OTP confirmation via terminal");
        println!("                   (or --password-stdin / --totp-code-stdin). Refuses once");
        println!("                   any MFA factor is already active.");
        println!("  --totp-code-stdin");
        println!("                   Read 6-digit TOTP confirmation code from standard input");
        println!("                   (only valid with --enroll-admin-totp)");
        println!(
            "  --backup <FILE>  Create a safe, WAL-consistent backup of the database and exit"
        );
        println!("  --validate       Validate configuration without starting server");
        println!("  --version, -v    Display service version");
        println!("  --help, -h       Display this help message");
        println!();
        println!("ENVIRONMENT VARIABLES:");
        println!("  MERCHANT_OS_ENV             Environment profile ('development', 'test', 'production')");
        println!("  MERCHANT_OS_CLOUD_HOST      Bind address (default: 127.0.0.1)");
        println!("  MERCHANT_OS_CLOUD_PORT      Bind port (default: 8080)");
        println!("  MERCHANT_OS_CLOUD_DB_PATH   Cloud database file path (required in production)");
        println!("  MERCHANT_OS_SERVER_SECRET   Server secret key (min 32 chars, required in production)");
        println!("  MERCHANT_OS_ALLOWED_ORIGINS Comma-separated allowed CORS origins (required in production)");
        println!("  MERCHANT_OS_WEBAUTHN_RP_ID  WebAuthn Relying Party ID domain (required in production)");
        println!("  MERCHANT_OS_WEBAUTHN_ALLOWED_ORIGINS Comma-separated explicit WebAuthn HTTPS origins (required in production)");
        println!("  MOS_TOTP_ENCRYPTION_KEY     32-byte Hex/Base64 TOTP encryption key (required in production)");
        println!(
            "  MERCHANT_OS_MAX_BODY_SIZE_BYTES  Max request body size in bytes (default: 2097152)"
        );
        println!("  MERCHANT_OS_REQUEST_TIMEOUT_MS   Request timeout in ms (default: 15000)");
        println!("  MERCHANT_OS_LOG_LEVEL       Logging level (default: info)");
        println!("  MERCHANT_OS_BOOTSTRAP_ADMIN_PASSWORD  Password for --bootstrap-admin (scrubbed immediately after reading)");
        std::process::exit(0);
    }

    if args.iter().any(|a| a == "--version" || a == "-v") {
        println!("merchant-os-cloud 0.1.0 (BUILD 07 - Production Cloud Infrastructure)");
        std::process::exit(0);
    }

    println!("============================================================");
    println!("Merchant OS 2.0 — Cloud & Merchant Account Service");
    println!("BUILD 07: Production Cloud Infrastructure");
    println!("============================================================");

    // 1. Load and validate configuration
    let config = CloudConfig::from_env();

    if let Err(err) = config.validate() {
        eprintln!("[CloudServer] FATAL: {}", err);
        eprintln!("[CloudServer] Startup aborted due to invalid production configuration.");
        std::process::exit(1);
    }

    println!("[CloudServer] Configuration validated successfully.");

    if args.iter().any(|a| a == "--validate") {
        println!(
            "[CloudServer] Configuration valid: {}",
            config.safe_summary()
        );
        std::process::exit(0);
    }

    // Validate mutually exclusive and dependent CLI options
    let has_bootstrap = args.iter().any(|a| a == "--bootstrap-admin");
    let has_enroll_totp = args.iter().any(|a| a == "--enroll-admin-totp");

    if has_bootstrap && has_enroll_totp {
        eprintln!("[CloudServer] FATAL: --bootstrap-admin and --enroll-admin-totp cannot be combined.");
        std::process::exit(1);
    }
    if args.iter().any(|a| a == "--full-name") && !has_bootstrap {
        eprintln!("[CloudServer] FATAL: --full-name can only be used with --bootstrap-admin.");
        std::process::exit(1);
    }
    if args.iter().any(|a| a == "--password-stdin") && !has_bootstrap && !has_enroll_totp {
        eprintln!("[CloudServer] FATAL: --password-stdin can only be used with --bootstrap-admin or --enroll-admin-totp.");
        std::process::exit(1);
    }
    if args.iter().any(|a| a == "--setup-secret-stdin") && !has_bootstrap {
        eprintln!("[CloudServer] FATAL: --setup-secret-stdin can only be used with --bootstrap-admin.");
        std::process::exit(1);
    }
    if args.iter().any(|a| a == "--totp-code-stdin") && !has_enroll_totp {
        eprintln!("[CloudServer] FATAL: --totp-code-stdin can only be used with --enroll-admin-totp.");
        std::process::exit(1);
    }

    // Parse and validate --enroll-admin-totp arguments before any database connection or write
    let enroll_totp_args = if has_enroll_totp {
        let mut i = 1;
        let mut username: Option<String> = None;
        let mut use_password_stdin = false;
        let mut use_totp_code_stdin = false;

        while i < args.len() {
            match args[i].as_str() {
                "--enroll-admin-totp" => {
                    if username.is_some() {
                        eprintln!(
                            "[CloudServer] FATAL: Duplicate --enroll-admin-totp argument provided."
                        );
                        std::process::exit(1);
                    }
                    i += 1;
                    match args.get(i) {
                        Some(u) if !u.starts_with('-') && !u.trim().is_empty() => {
                            username = Some(u.clone());
                        }
                        _ => {
                            eprintln!("[CloudServer] FATAL: --enroll-admin-totp requires a non-empty username argument.");
                            std::process::exit(1);
                        }
                    }
                }
                "--password-stdin" => {
                    if use_password_stdin {
                        eprintln!(
                            "[CloudServer] FATAL: Duplicate --password-stdin argument provided."
                        );
                        std::process::exit(1);
                    }
                    use_password_stdin = true;
                }
                "--totp-code-stdin" => {
                    if use_totp_code_stdin {
                        eprintln!(
                            "[CloudServer] FATAL: Duplicate --totp-code-stdin argument provided."
                        );
                        std::process::exit(1);
                    }
                    use_totp_code_stdin = true;
                }
                _ => {
                    eprintln!("[CloudServer] FATAL: Unexpected positional argument or unrecognized option detected. Plaintext passwords, TOTP secrets, or OTP codes are never accepted as command-line arguments.");
                    std::process::exit(1);
                }
            }
            i += 1;
        }

        let username = match username {
            Some(u) => u,
            None => {
                eprintln!("[CloudServer] FATAL: --enroll-admin-totp requires a username argument.");
                std::process::exit(1);
            }
        };

        Some((username, use_password_stdin, use_totp_code_stdin))
    } else {
        None
    };

    // Parse and validate --bootstrap-admin arguments before any database connection or write
    let bootstrap_args = if has_bootstrap {
        let mut i = 1;
        let mut username: Option<String> = None;
        let mut full_name: Option<String> = None;
        let mut use_password_stdin = false;
        let mut use_secret_stdin = false;

        while i < args.len() {
            match args[i].as_str() {
                "--bootstrap-admin" => {
                    if username.is_some() {
                        eprintln!(
                            "[CloudServer] FATAL: Duplicate --bootstrap-admin argument provided."
                        );
                        std::process::exit(1);
                    }
                    i += 1;
                    match args.get(i) {
                        Some(u) if !u.starts_with('-') && !u.trim().is_empty() => {
                            username = Some(u.clone());
                        }
                        _ => {
                            eprintln!("[CloudServer] FATAL: --bootstrap-admin requires a non-empty username argument.");
                            std::process::exit(1);
                        }
                    }
                }
                "--full-name" => {
                    if full_name.is_some() {
                        eprintln!("[CloudServer] FATAL: Duplicate --full-name argument provided.");
                        std::process::exit(1);
                    }
                    i += 1;
                    match args.get(i) {
                        Some(name) if !name.starts_with('-') && !name.trim().is_empty() => {
                            full_name = Some(name.clone());
                        }
                        _ => {
                            eprintln!("[CloudServer] FATAL: --full-name requires a non-empty name argument.");
                            std::process::exit(1);
                        }
                    }
                }
                "--password-stdin" => {
                    if use_password_stdin {
                        eprintln!(
                            "[CloudServer] FATAL: Duplicate --password-stdin argument provided."
                        );
                        std::process::exit(1);
                    }
                    use_password_stdin = true;
                }
                "--setup-secret-stdin" => {
                    if use_secret_stdin {
                        eprintln!(
                            "[CloudServer] FATAL: Duplicate --setup-secret-stdin argument provided."
                        );
                        std::process::exit(1);
                    }
                    use_secret_stdin = true;
                }
                _ => {
                    eprintln!("[CloudServer] FATAL: Unexpected positional argument or unrecognized option detected. Plaintext passwords or secrets are never accepted as command-line arguments. To specify an administrator full name, use --full-name <NAME>.");
                    std::process::exit(1);
                }
            }
            i += 1;
        }

        let username = match username {
            Some(u) => u,
            None => {
                eprintln!("[CloudServer] FATAL: --bootstrap-admin requires a username argument.");
                std::process::exit(1);
            }
        };

        let resolved_full_name = full_name.unwrap_or_else(|| "Platform Administrator".to_string());
        Some((username, resolved_full_name, use_password_stdin, use_secret_stdin))
    } else {
        None
    };

    // 2. Initialize Cloud Database & apply migrations
    println!(
        "[CloudServer] Initializing cloud database at: {}",
        config.database_path
    );
    let db = match CloudDatabaseManager::open(&config.database_path) {
        Ok(manager) => {
            println!("[CloudServer] Cloud database initialized and migrations verified.");
            Arc::new(manager)
        }
        Err(e) => {
            eprintln!(
                "[CloudServer] FATAL: Failed to initialize cloud database: {}",
                e
            );
            std::process::exit(1);
        }
    };

    if args.iter().any(|a| a == "--migrate") {
        println!("[CloudServer] Database migrations applied successfully. Exiting.");
        std::process::exit(0);
    }

    if let Some((username, full_name, use_password_stdin, use_secret_stdin)) = bootstrap_args {
        // Reject environment variable setup secret input
        if std::env::var("MERCHANT_OS_BOOTSTRAP_SETUP_KEY").is_ok() {
            unsafe {
                std::env::remove_var("MERCHANT_OS_BOOTSTRAP_SETUP_KEY");
            }
            eprintln!("[CloudServer] FATAL: Supplying setup secret via MERCHANT_OS_BOOTSTRAP_SETUP_KEY environment variable is prohibited for security. Use secure standard input (--setup-secret-stdin) or the masked interactive prompt.");
            std::process::exit(1);
        }

        // Read setup secret strictly from stdin or interactive terminal prompt
        let setup_secret = if use_secret_stdin {
            match read_password_from_stdin() {
                Ok(s) if !s.trim().is_empty() => s,
                Ok(_) => {
                    eprintln!("[CloudServer] FATAL: Setup secret provided via stdin cannot be empty.");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!(
                        "[CloudServer] FATAL: Failed to read setup secret from stdin: {}",
                        e
                    );
                    std::process::exit(1);
                }
            }
        } else if std::io::stdin().is_terminal() {
            eprint!("Enter one-time setup secret (min 32 chars): ");
            let _ = std::io::stderr().flush();
            match read_password_terminal() {
                Ok(s) if !s.trim().is_empty() => s,
                Ok(_) => {
                    eprintln!("[CloudServer] FATAL: Setup secret cannot be empty.");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!(
                        "[CloudServer] FATAL: Failed to read setup secret interactively: {}",
                        e
                    );
                    std::process::exit(1);
                }
            }
        } else {
            eprintln!("[CloudServer] FATAL: Non-interactive session detected without setup secret. Provide setup secret via --setup-secret-stdin.");
            std::process::exit(1);
        };

        if setup_secret.trim().len() < 32 {
            eprintln!("[CloudServer] FATAL: Setup secret must be at least 32 characters long.");
            std::process::exit(1);
        }

        // Read password
        let password = if use_password_stdin {
            match read_password_from_stdin() {
                Ok(p) if !p.trim().is_empty() => p,
                Ok(_) => {
                    eprintln!("[CloudServer] FATAL: Password provided via stdin cannot be empty.");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!(
                        "[CloudServer] FATAL: Failed to read password from stdin: {}",
                        e
                    );
                    std::process::exit(1);
                }
            }
        } else if let Ok(env_pass) = std::env::var("MERCHANT_OS_BOOTSTRAP_ADMIN_PASSWORD") {
            // Immediately remove from process environment
            unsafe {
                std::env::remove_var("MERCHANT_OS_BOOTSTRAP_ADMIN_PASSWORD");
            }
            if env_pass.trim().is_empty() {
                eprintln!("[CloudServer] FATAL: MERCHANT_OS_BOOTSTRAP_ADMIN_PASSWORD environment variable cannot be empty.");
                std::process::exit(1);
            }
            env_pass
        } else if std::io::stdin().is_terminal() {
            eprint!("Enter platform administrator password (min 14 chars): ");
            let _ = std::io::stderr().flush();
            match read_password_terminal() {
                Ok(p) if !p.trim().is_empty() => p,
                Ok(_) => {
                    eprintln!("[CloudServer] FATAL: Password cannot be empty.");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!(
                        "[CloudServer] FATAL: Failed to read password interactively: {}",
                        e
                    );
                    std::process::exit(1);
                }
            }
        } else {
            eprintln!("[CloudServer] FATAL: Non-interactive session detected without password input. Provide password via --password-stdin or the MERCHANT_OS_BOOTSTRAP_ADMIN_PASSWORD environment variable.");
            std::process::exit(1);
        };

        if password.len() < 14 {
            eprintln!("[CloudServer] FATAL: Password must be at least 14 characters long.");
            std::process::exit(1);
        }

        println!(
            "[CloudServer] Executing initial platform administrator bootstrap for username: {}",
            username
        );
        let admin_service = desktop_lib::control_center::service::ControlCenterService::new();
        let bootstrap_result = db.with_connection(|conn| {
            admin_service
                .bootstrap_platform_admin(conn, &username, &password, &full_name, &setup_secret)
                .map_err(|e| e.to_string())
        });

        match bootstrap_result {
            Ok(outcome) => {
                println!("============================================================");
                println!("PLATFORM ADMINISTRATOR BOOTSTRAP COMPLETE");
                println!("============================================================");
                println!("Admin ID:   {}", outcome.admin.id);
                println!("Username:   {}", outcome.admin.username);
                println!("Role:       {}", outcome.admin.role.as_str());
                println!();
                println!("EMERGENCY ONE-TIME RECOVERY CODES");
                println!("Store these 10 recovery codes in a secure, offline location.");
                println!("These codes are displayed ONCE and CANNOT be retrieved again.");
                println!("Each code can be used exactly once to recover administrator access.");
                println!("------------------------------------------------------------");
                for (idx, code) in outcome.recovery_codes.iter().enumerate() {
                    println!("  {:2}: {}", idx + 1, code);
                }
                println!("============================================================");
                println!("Initial provisioning is permanently closed.");
                println!("============================================================");

                // Decision 1: On an interactive host terminal, immediately complete out-of-band
                // first-factor TOTP enrollment and OTP confirmation before exiting.
                // In non-interactive piped runs, network login remains strictly blocked until
                // initial MFA is confirmed via `merchant-os-cloud --enroll-admin-totp <USERNAME>`.
                if std::io::stdin().is_terminal() {
                    let init_totp = db.with_connection(|conn| {
                        admin_service
                            .initiate_cli_initial_totp_enrollment(
                                conn,
                                &outcome.admin.username,
                                &password,
                                "Merchant OS",
                            )
                            .map_err(|e| e.to_string())
                    });
                    match init_totp {
                        Ok(enroll) => {
                            println!();
                            println!("INITIAL OUT-OF-BAND TOTP MFA ENROLLMENT (DISPLAYED ONCE)");
                            println!("Scan or enter this secret in your authenticator app now:");
                            println!("  TOTP Secret: {}", enroll.secret);
                            println!("  OTPAuth URI: {}", enroll.otpauth_url);
                            println!("------------------------------------------------------------");
                            let _ = std::io::stdout().flush();

                            let mut confirmed = false;
                            for attempt in 1..=3 {
                                eprint!(
                                    "Enter 6-digit TOTP confirmation code (attempt {}/3): ",
                                    attempt
                                );
                                let _ = std::io::stderr().flush();
                                match read_password_from_stdin() {
                                    Ok(code) => {
                                        let confirm_res = db.with_connection(|conn| {
                                            admin_service
                                                .confirm_cli_initial_totp_enrollment(
                                                    conn,
                                                    &outcome.admin.username,
                                                    &code,
                                                )
                                                .map_err(|e| e.to_string())
                                        });
                                        if confirm_res.is_ok() {
                                            println!("[CloudServer] Initial TOTP MFA enrollment confirmed and encrypted at rest.");
                                            confirmed = true;
                                            break;
                                        } else {
                                            eprintln!("[CloudServer] Invalid TOTP confirmation code.");
                                        }
                                    }
                                    Err(_) => break,
                                }
                            }
                            if !confirmed {
                                eprintln!(
                                    "[CloudServer] WARNING: Initial TOTP MFA was not confirmed. Network login remains blocked until you run: merchant-os-cloud --enroll-admin-totp {}",
                                    outcome.admin.username
                                );
                            }
                        }
                        Err(e) => {
                            eprintln!(
                                "[CloudServer] WARNING: Could not initialize TOTP enrollment: {}. Network login remains blocked until you run: merchant-os-cloud --enroll-admin-totp {}",
                                e, outcome.admin.username
                            );
                        }
                    }
                } else {
                    println!(
                        "[CloudServer] Mandatory MFA Notice: Network login remains blocked until initial TOTP enrollment is confirmed via: merchant-os-cloud --enroll-admin-totp {}",
                        outcome.admin.username
                    );
                }

                std::process::exit(0);
            }
            Err(e) => {
                eprintln!(
                    "[CloudServer] FATAL: Failed to bootstrap platform administrator: {}",
                    e
                );
                std::process::exit(1);
            }
        }
    }

    if let Some((username, use_password_stdin, use_totp_code_stdin)) = enroll_totp_args {
        // Prohibit environment-variable TOTP code or secret injection
        for forbidden_env in [
            "MERCHANT_OS_TOTP_CODE",
            "MERCHANT_OS_BOOTSTRAP_TOTP_CODE",
            "MERCHANT_OS_TOTP_SECRET",
        ] {
            if std::env::var(forbidden_env).is_ok() {
                unsafe {
                    std::env::remove_var(forbidden_env);
                }
                eprintln!(
                    "[CloudServer] FATAL: Supplying TOTP codes or secrets via {} environment variable is prohibited for security.",
                    forbidden_env
                );
                std::process::exit(1);
            }
        }

        // Read administrator password via stdin or masked interactive terminal prompt
        let password = if use_password_stdin {
            match read_password_from_stdin() {
                Ok(p) if !p.trim().is_empty() => p,
                Ok(_) => {
                    eprintln!("[CloudServer] FATAL: Password provided via stdin cannot be empty.");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!(
                        "[CloudServer] FATAL: Failed to read password from stdin: {}",
                        e
                    );
                    std::process::exit(1);
                }
            }
        } else if std::io::stdin().is_terminal() {
            eprint!("Enter platform administrator password: ");
            let _ = std::io::stderr().flush();
            match read_password_terminal() {
                Ok(p) if !p.trim().is_empty() => p,
                Ok(_) => {
                    eprintln!("[CloudServer] FATAL: Password cannot be empty.");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!(
                        "[CloudServer] FATAL: Failed to read password interactively: {}",
                        e
                    );
                    std::process::exit(1);
                }
            }
        } else {
            eprintln!("[CloudServer] FATAL: Non-interactive session detected without --password-stdin.");
            std::process::exit(1);
        };

        let admin_service = desktop_lib::control_center::service::ControlCenterService::new();
        let enroll_result = db.with_connection(|conn| {
            admin_service
                .initiate_cli_initial_totp_enrollment(conn, &username, &password, "Merchant OS")
                .map_err(|e| e.to_string())
        });

        let enroll = match enroll_result {
            Ok(e) => e,
            Err(e) => {
                eprintln!(
                    "[CloudServer] FATAL: Initial TOTP enrollment failed: {}",
                    e
                );
                std::process::exit(1);
            }
        };

        println!("============================================================");
        println!("INITIAL OUT-OF-BAND TOTP MFA ENROLLMENT (DISPLAYED ONCE)");
        println!("============================================================");
        println!("Username:    {}", username.trim().to_lowercase());
        println!("TOTP Secret: {}", enroll.secret);
        println!("OTPAuth URI: {}", enroll.otpauth_url);
        println!("------------------------------------------------------------");
        let _ = std::io::stdout().flush();

        let confirm_code = if use_totp_code_stdin {
            match read_password_from_stdin() {
                Ok(c) if !c.trim().is_empty() => c,
                Ok(_) => {
                    eprintln!("[CloudServer] FATAL: TOTP confirmation code cannot be empty.");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!(
                        "[CloudServer] FATAL: Failed to read TOTP confirmation code from stdin: {}",
                        e
                    );
                    std::process::exit(1);
                }
            }
        } else if std::io::stdin().is_terminal() {
            eprint!("Enter 6-digit TOTP confirmation code: ");
            let _ = std::io::stderr().flush();
            match read_password_from_stdin() {
                Ok(c) if !c.trim().is_empty() => c,
                Ok(_) => {
                    eprintln!("[CloudServer] FATAL: TOTP confirmation code cannot be empty.");
                    std::process::exit(1);
                }
                Err(e) => {
                    eprintln!(
                        "[CloudServer] FATAL: Failed to read TOTP confirmation code interactively: {}",
                        e
                    );
                    std::process::exit(1);
                }
            }
        } else {
            eprintln!("[CloudServer] FATAL: Non-interactive session detected without --totp-code-stdin.");
            std::process::exit(1);
        };

        let confirm_res = db.with_connection(|conn| {
            admin_service
                .confirm_cli_initial_totp_enrollment(conn, &username, &confirm_code)
                .map_err(|e| e.to_string())
        });

        match confirm_res {
            Ok(()) => {
                println!("============================================================");
                println!("INITIAL TOTP MFA ENROLLMENT CONFIRMED");
                println!("============================================================");
                println!("Encrypted TOTP factor is now active for administrator login.");
                std::process::exit(0);
            }
            Err(e) => {
                eprintln!(
                    "[CloudServer] FATAL: TOTP confirmation failed: {}. Network login remains blocked.",
                    e
                );
                std::process::exit(1);
            }
        }
    }

    if let Some(pos) = args.iter().position(|a| a == "--backup") {
        if let Some(dest_file) = args.get(pos + 1) {
            println!(
                "[CloudServer] Executing live database backup to: {}",
                dest_file
            );
            if let Err(e) = db.backup(dest_file) {
                eprintln!("[CloudServer] FATAL: Database backup failed: {}", e);
                std::process::exit(1);
            }
            println!("[CloudServer] Database backup completed successfully. Exiting.");
            std::process::exit(0);
        } else {
            eprintln!("[CloudServer] FATAL: --backup requires a destination file argument.");
            std::process::exit(1);
        }
    }

    // 3. Initialize and start HTTP server
    let server = Arc::new(CloudHttpServer::new(config, db));

    // Start server listener loop
    if let Err(e) = server.start() {
        eprintln!("[CloudServer] Server terminated with error: {}", e);
        std::process::exit(1);
    }
}

fn read_password_from_stdin() -> std::io::Result<String> {
    use std::io::BufRead;
    let stdin = std::io::stdin();
    let mut reader = stdin.lock();
    let mut password = String::new();
    reader.read_line(&mut password)?;
    Ok(password.trim_end_matches(['\r', '\n']).to_string())
}

#[cfg(windows)]
fn read_password_terminal() -> std::io::Result<String> {
    use std::io::{self, BufRead};
    type HANDLE = *mut std::ffi::c_void;
    type BOOL = i32;
    type DWORD = u32;

    const STD_INPUT_HANDLE: DWORD = -10i32 as u32;
    const ENABLE_ECHO_INPUT: DWORD = 0x0004;

    extern "system" {
        fn GetStdHandle(nStdHandle: DWORD) -> HANDLE;
        fn GetConsoleMode(hConsoleHandle: HANDLE, lpMode: *mut DWORD) -> BOOL;
        fn SetConsoleMode(hConsoleHandle: HANDLE, dwMode: DWORD) -> BOOL;
    }

    unsafe {
        let handle = GetStdHandle(STD_INPUT_HANDLE);
        let mut original_mode: DWORD = 0;
        if GetConsoleMode(handle, &mut original_mode) == 0 {
            return Err(io::Error::last_os_error());
        }

        let no_echo_mode = original_mode & !ENABLE_ECHO_INPUT;
        if SetConsoleMode(handle, no_echo_mode) == 0 {
            return Err(io::Error::last_os_error());
        }

        let stdin = io::stdin();
        let mut reader = stdin.lock();
        let mut password = String::new();
        let read_res = reader.read_line(&mut password);

        let _ = SetConsoleMode(handle, original_mode);
        eprintln!();

        read_res?;
        Ok(password.trim_end_matches(['\r', '\n']).to_string())
    }
}

#[cfg(not(windows))]
fn read_password_terminal() -> std::io::Result<String> {
    use std::io::{self, BufRead};
    use std::os::fd::AsRawFd;

    #[repr(C)]
    struct Termios {
        c_iflag: usize,
        c_oflag: usize,
        c_cflag: usize,
        c_lflag: usize,
        c_line: u8,
        c_cc: [u8; 32],
        c_ispeed: usize,
        c_ospeed: usize,
    }

    const ECHO: usize = 0x0008;
    const TCSANOW: i32 = 0;

    extern "C" {
        fn tcgetattr(fd: i32, termios_p: *mut Termios) -> i32;
        fn tcsetattr(fd: i32, optional_actions: i32, termios_p: *const Termios) -> i32;
    }

    let stdin = io::stdin();
    let fd = stdin.as_raw_fd();
    unsafe {
        let mut orig_termios = std::mem::zeroed::<Termios>();
        if tcgetattr(fd, &mut orig_termios) != 0 {
            return Err(io::Error::last_os_error());
        }

        let mut no_echo = orig_termios;
        no_echo.c_lflag &= !ECHO;

        if tcsetattr(fd, TCSANOW, &no_echo) != 0 {
            return Err(io::Error::last_os_error());
        }

        let mut reader = stdin.lock();
        let mut password = String::new();
        let read_res = reader.read_line(&mut password);

        let _ = tcsetattr(fd, TCSANOW, &orig_termios);
        eprintln!();

        read_res?;
        Ok(password.trim_end_matches(['\r', '\n']).to_string())
    }
}
