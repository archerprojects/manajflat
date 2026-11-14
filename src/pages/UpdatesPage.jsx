// ManajFlat — pages/UpdatesPage.jsx
// Version 1.0.0 — Saturday 14 November 2026
// Lists available updates via flatpak remote-ls --updates.
// Update operations use pkexec — polkit dialog per operation.

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import ConfirmDialog from '../components/shared/ConfirmDialog';

function formatSize(bytes) {
  if (!bytes) return '—';
  if (bytes >= 1073741824) return (bytes / 1073741824).toFixed(1) + ' GB';
  if (bytes >= 1048576)    return (bytes / 1048576).toFixed(1) + ' MB';
  return (bytes / 1024).toFixed(0) + ' KB';
}

// Unwrap Tauri AppError variants — { VariantName: "message" }
function extractError(e) {
  if (typeof e === 'string') return e;
  if (e && typeof e === 'object') {
    const val = Object.values(e)[0];
    if (val && typeof val === 'string') return val;
    if (e.message) return e.message;
    return JSON.stringify(e);
  }
  return String(e);
}

export default function UpdatesPage() {
  const [updates, setUpdates]       = useState([]);
  const [loading, setLoading]       = useState(false);
  const [error, setError]           = useState(null);
  const [selected, setSelected]     = useState(null);
  const [confirming, setConfirming] = useState(null); // 'single' | 'all'
  const [updating, setUpdating]     = useState(false);
  const [successMsg, setSuccessMsg] = useState(null);

  const loadUpdates = async () => {
    setLoading(true);
    setError(null);
    setSuccessMsg(null);
    try {
      const list = await invoke('list_updates');
      setUpdates(list);
      if (selected && !list.find(u => u.app_id === selected.app_id)) {
        setSelected(null);
      }
    } catch (e) {
      setError(extractError(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => { loadUpdates(); }, []);

  const handleUpdateSingle = async () => {
    setConfirming(null);
    setUpdating(true);
    setError(null);
    try {
      await invoke('update_app', { appId: selected.app_id });
      setSuccessMsg(`${selected.name || selected.app_id} updated successfully.`);
      setSelected(null);
      await loadUpdates();
    } catch (e) {
      setError(extractError(e));
    } finally {
      setUpdating(false);
    }
  };

  const handleUpdateAll = async () => {
    setConfirming(null);
    setUpdating(true);
    setError(null);
    try {
      await invoke('update_all');
      setSuccessMsg('All updates installed successfully.');
      setSelected(null);
      await loadUpdates();
    } catch (e) {
      setError(extractError(e));
    } finally {
      setUpdating(false);
    }
  };

  return (
    <div className="updates-page">

      <div className="page-header">
        <h1>Updates</h1>
        <div className="page-header-actions">
          <button className="btn btn-secondary" onClick={loadUpdates} disabled={loading || updating}>
            Refresh
          </button>
          {updates.length > 0 && (
            <button
              className="btn btn-primary"
              onClick={() => setConfirming('all')}
              disabled={updating || loading}
            >
              {updating ? 'Updating…' : `Update All (${updates.length})`}
            </button>
          )}
        </div>
      </div>

      {error      && <div className="error-banner">{error}</div>}
      {successMsg && <div className="success-banner">{successMsg}</div>}

      <div className="installed-layout">

        {/* List */}
        <div className="app-list">
          {loading && <div className="state-msg">Checking for updates…</div>}
          {!loading && updates.length === 0 && !error && (
            <div className="state-msg">All apps are up to date.</div>
          )}
          {updates.map(u => (
            <div
              key={u.app_id}
              className={`app-row ${selected?.app_id === u.app_id ? 'active' : ''}`}
              onClick={() => setSelected(u)}
            >
              <div className="app-row-name">{u.name || u.app_id}</div>
              <div className="app-row-meta">
                <span className="app-row-version">{u.app_id}</span>
                {u.available_version && (
                  <span className="update-badge">→ {u.available_version}</span>
                )}
              </div>
            </div>
          ))}
        </div>

        {/* Detail */}
        <div className="detail-panel">
          {!selected ? (
            <div className="detail-empty">
              {updates.length > 0 ? 'Select an app to update.' : ''}
            </div>
          ) : (
            <div className="detail-content">
              <div className="detail-name">{selected.name || selected.app_id}</div>
              <div className="detail-id">{selected.app_id}</div>

              <div className="detail-grid">
                <span className="detail-label">Current</span>
                <span className="detail-value">{selected.current_version || '—'}</span>

                <span className="detail-label">Available</span>
                <span className="detail-value">{selected.available_version || '—'}</span>

                <span className="detail-label">Branch</span>
                <span className="detail-value">{selected.branch}</span>

                <span className="detail-label">Arch</span>
                <span className="detail-value">{selected.arch}</span>

                <span className="detail-label">Size</span>
                <span className="detail-value">{formatSize(selected.installed_size)}</span>
              </div>

              <div className="detail-actions">
                <button
                  className="btn btn-primary"
                  onClick={() => setConfirming('single')}
                  disabled={updating}
                >
                  {updating ? 'Updating…' : 'Update'}
                </button>
              </div>
            </div>
          )}
        </div>
      </div>

      {confirming === 'single' && selected && (
        <ConfirmDialog
          title="Update app?"
          message={`Update ${selected.name || selected.app_id}${selected.available_version ? ` to ${selected.available_version}` : ''}?`}
          onConfirm={handleUpdateSingle}
          onCancel={() => setConfirming(null)}
        />
      )}

      {confirming === 'all' && (
        <ConfirmDialog
          title="Update all apps?"
          message={`Update all ${updates.length} app${updates.length > 1 ? 's' : ''} with available updates?`}
          onConfirm={handleUpdateAll}
          onCancel={() => setConfirming(null)}
        />
      )}
    </div>
  );
}
