// ManajFlat — App.jsx
// Version 1.0.0 — Saturday 14 November 2026
// Root component. Handles theme detection, top-level navigation, and
// .flatpak bundle paths arriving via Open With / double-click:
//   - cold start: pulled from backend via take_pending_bundle
//   - running instance: "bundle-opened" event from single-instance plugin
// Either way, navigation switches to Install from File and the path is handed down.

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { listen } from '@tauri-apps/api/event';
import InstalledPage    from './pages/InstalledPage';
import BrowsePage       from './pages/BrowsePage';
import InstallFilePage  from './pages/InstallFilePage';
import UpdatesPage      from './pages/UpdatesPage';
import HousekeepingPage from './pages/HousekeepingPage';
import RemotesPage      from './pages/RemotesPage';
import PermissionsPage  from './pages/PermissionsPage';

const PAGES = ['installed', 'browse', 'installfile', 'updates', 'housekeeping', 'remotes', 'permissions'];

const PAGE_LABELS = {
  installed:    'Installed',
  browse:       'Browse Flathub',
  installfile:  'Install from File',
  updates:      'Updates',
  housekeeping: 'Housekeeping',
  remotes:      'Remotes',
  permissions:  'Permissions',
};

export default function App() {
  const [page, setPage] = useState('installed');
  const [pendingBundle, setPendingBundle] = useState(null);

  // Detect theme on mount, poll for runtime changes every 30s
  useEffect(() => {
    const applyTheme = (t) => document.documentElement.setAttribute('data-theme', t);
    invoke('get_theme').then(applyTheme);
    const interval = setInterval(() => invoke('get_theme').then(applyTheme), 30000);
    return () => clearInterval(interval);
  }, []);

  // Bundle routing — cold-start pickup plus running-instance event
  useEffect(() => {
    const routeBundle = (path) => {
      if (!path) return;
      setPendingBundle(path);
      setPage('installfile');
    };
    invoke('take_pending_bundle').then(routeBundle).catch(() => {});
    const unlisten = listen('bundle-opened', (e) => routeBundle(e.payload));
    return () => { unlisten.then((f) => f()); };
  }, []);

  const renderPage = () => {
    switch (page) {
      case 'installed':    return <InstalledPage />;
      case 'browse':       return <BrowsePage />;
      case 'installfile':
        return (
          <InstallFilePage
            pendingBundle={pendingBundle}
            onBundleConsumed={() => setPendingBundle(null)}
          />
        );
      case 'updates':      return <UpdatesPage />;
      case 'housekeeping': return <HousekeepingPage />;
      case 'remotes':      return <RemotesPage />;
      case 'permissions':  return <PermissionsPage />;
      default:             return <InstalledPage />;
    }
  };

  return (
    <div className="app-root">
      <nav className="sidebar">
        {PAGES.map((p) => (
          <button
            key={p}
            className={`nav-item ${page === p ? 'active' : ''}`}
            onClick={() => setPage(p)}
          >
            {PAGE_LABELS[p]}
          </button>
        ))}
      </nav>
      <main className="main-content">
        {renderPage()}
      </main>
    </div>
  );
}
