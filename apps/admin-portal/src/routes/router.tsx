import React, { createContext, useContext, useEffect, useState, useCallback } from "react";
import { ROUTES, type AppRoute } from "../types/routes";

interface RouterContextType {
  currentPath: string;
  navigate: (path: AppRoute) => void;
}

const RouterContext = createContext<RouterContextType>({
  currentPath: ROUTES.HOME,
  navigate: () => {},
});

/**
 * Normalizes browser path.
 */
function normalizePath(rawPath: string): string {
  if (!rawPath || rawPath.trim() === "") return ROUTES.HOME;
  const path = rawPath.trim();
  const qIndex = path.indexOf("?");
  const withoutQuery = qIndex >= 0 ? path.slice(0, qIndex) : path;
  const hIndex = withoutQuery.indexOf("#");
  const clean = hIndex >= 0 ? withoutQuery.slice(0, hIndex) : withoutQuery;
  return clean === "" ? ROUTES.HOME : clean;
}

export interface RouterProviderProps {
  initialPath?: string;
  children: React.ReactNode;
}

export const RouterProvider: React.FC<RouterProviderProps> = ({
  initialPath,
  children,
}) => {
  const [currentPath, setCurrentPath] = useState<string>(() => {
    if (initialPath) return normalizePath(initialPath);
    if (typeof window !== "undefined" && window.location) {
      return normalizePath(window.location.pathname);
    }
    return ROUTES.HOME;
  });

  useEffect(() => {
    if (typeof window === "undefined") return;

    const handlePopState = () => {
      setCurrentPath(normalizePath(window.location.pathname));
    };

    window.addEventListener("popstate", handlePopState);
    return () => {
      window.removeEventListener("popstate", handlePopState);
    };
  }, []);

  const navigate = useCallback((targetPath: AppRoute) => {
    const normalized = normalizePath(targetPath);
    setCurrentPath(normalized);

    if (typeof window !== "undefined" && window.history) {
      if (window.location.pathname !== normalized) {
        window.history.pushState(null, "", normalized);
      }
    }
  }, []);

  return (
    <RouterContext.Provider value={{ currentPath, navigate }}>
      {children}
    </RouterContext.Provider>
  );
};

export function useRouter(): RouterContextType {
  return useContext(RouterContext);
}

export interface LinkProps extends React.AnchorHTMLAttributes<HTMLAnchorElement> {
  to: AppRoute;
  children: React.ReactNode;
}

export const Link: React.FC<LinkProps> = ({ to, children, className, ...rest }) => {
  const { navigate } = useRouter();

  const handleClick = (e: React.MouseEvent<HTMLAnchorElement>) => {
    // Let browser handle modifier keys (Ctrl+click for new tab, etc.)
    if (e.metaKey || e.ctrlKey || e.shiftKey || e.altKey) {
      return;
    }
    e.preventDefault();
    navigate(to);
  };

  return (
    <a href={to} onClick={handleClick} className={className} {...rest}>
      {children}
    </a>
  );
};
