import React from "react";
import { Link } from "../routes/router";
import { ROUTES } from "../types/routes";

export const NotFoundPage: React.FC = () => {
  return (
    <div className="page-card not-found-card">
      <div className="not-found-code">404</div>
      <h2 className="not-found-title">Page Not Found</h2>
      <p className="not-found-desc">
        The requested administrative route does not exist or has been moved.
      </p>
      <div className="not-found-actions">
        <Link to={ROUTES.DASHBOARD} className="btn btn-primary">
          Return to Dashboard
        </Link>
        <Link to={ROUTES.LOGIN} className="btn btn-outline">
          Go to Login
        </Link>
      </div>
    </div>
  );
};

