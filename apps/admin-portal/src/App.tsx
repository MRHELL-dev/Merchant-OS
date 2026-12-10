import React from "react";
import { RouterProvider, useRouter } from "./routes/router";
import { Layout } from "./components/Layout";
import { LoginPage } from "./pages/LoginPage";
import { DashboardPage } from "./pages/DashboardPage";
import { NotFoundPage } from "./pages/NotFoundPage";
import { ROUTES } from "./types/routes";

const RouteDispatcher: React.FC = () => {
  const { currentPath } = useRouter();

  switch (currentPath) {
    case ROUTES.HOME:
    case ROUTES.DASHBOARD:
      return <DashboardPage />;
    case ROUTES.LOGIN:
      return <LoginPage />;
    case ROUTES.NOT_FOUND:
      return <NotFoundPage />;
    default:
      return <NotFoundPage />;
  }
};

export interface AppProps {
  initialPath?: string;
}

export const App: React.FC<AppProps> = ({ initialPath }) => {
  return (
    <RouterProvider initialPath={initialPath}>
      <Layout>
        <RouteDispatcher />
      </Layout>
    </RouterProvider>
  );
};

export default App;

