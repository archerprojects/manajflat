// ManajFlat — pages/InstalledPage.jsx
// Version 1.0.3 — Tuesday 8 December 2026
// Installed apps list (system-wide and per-user) with detail panel, single and batch uninstall.
// An app's key is installation:id — the same ID can be installed in both.
// Checkbox selection is independent of row click — detail and selection are separate actions.
// After "Application Only" uninstall, checks for remaining user data and offers cleanup.

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import ConfirmDialog from '../components/shared/ConfirmDialog';

function formatSize(bytes) {
  if (!bytes) return '—';
  if (bytes >= 1073741824) return (bytes / 1073741824).toFixed(1) + ' GB';
  if (bytes >= 1048576)    return (bytes / 1048576).toFixed(1) + ' MB';
  return (bytes / 1024).toFixed(0) + ' KB';
}

function Spinner() {
  return <span className="spinner" aria-label="Working…" />;
}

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

// Confirm-text tail: per-user uninstalls need no password; system ones still do.
function userNote(apps) {
  const users = apps.filter(a => a.installation === 'user').length;
  if (users === 0) return '';
  if (users === apps.length) return '\n\nPer-user install — no password needed.';
  return '\n\nPer-user apps are removed without a password; system-wide apps ask for one.';
}

// Success-message tail for user data: removed, or kept for apps still installed
// elsewhere (e.g. a per-user copy shares ~/.var/app/<id>).
function dataNote(removeData, kept) {
  if (!removeData) return '';
  if (Array.isArray(kept) && kept.length > 0) {
    return ` User data kept for ${kept.join(', ')} — still installed for this user or system-wide.`;
  }
  return ' User data removed.';
}

// Unique per copy: the same app ID can be installed system-wide and per-user.
function appKey(app) {
  return `${app.installation}:${app.id}`;
}

function installationLabel(app) {
  return app.installation === 'user' ? 'This user' : 'System-wide';
}

export default function InstalledPage() {
  const [apps, setApps]               = useState([]);
  const [loading, setLoading]         = useState(true);
  const [error, setError]             = useState(null);
  const [selected, setSelected]       = useState(null);
  const [search, setSearch]           = useState('');
  const [checked, setChecked]         = useState(new Set());
  const [confirm, setConfirm]         = useState(null); // { type: 'single'|'batch'|'orphan', ... }
  const [uninstalling, setUninstalling] = useState(false);
  const [successMsg, setSuccessMsg]   = useState(null);
  // Orphan prompt state — shown after "Application Only" uninstall if data remains
  const [orphanPrompt, setOrphanPrompt] = useState(null); // { appId, appName, size }
  const [removingOrphan, setRemovingOrphan] = useState(false);

  const load = async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await invoke('list_installed');
      list.sort((a, b) => a.name.localeCompare(b.name));
      setApps(list);
      setChecked(new Set());
    } catch (e) {
      setError(extractError(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => { load(); }, []);

  const filtered = apps.filter(a =>
    a.name.toLowerCase().includes(search.toLowerCase()) ||
    a.id.toLowerCase().includes(search.toLowerCase())
  );

  const toggleCheck = (e, key) => {
    e.stopPropagation();
    setChecked(prev => {
      const next = new Set(prev);
      next.has(key) ? next.delete(key) : next.add(key);
      return next;
    });
  };

  const checkedApps = apps.filter(a => checked.has(appKey(a)));
  const checkedSize = checkedApps.reduce((sum, a) => sum + (a.install_size || 0), 0);

  const handleUninstall = (removeData) => {
    setSuccessMsg(null);
    setError(null);
    setOrphanPrompt(null);
    setConfirm({ type: 'single', app: selected, removeData });
  };

  const handleBatchUninstall = (removeData) => {
    setSuccessMsg(null);
    setError(null);
    setOrphanPrompt(null);
    setConfirm({ type: 'batch', removeData });
  };

  const confirmUninstall = async () => {
    const c = confirm;
    setConfirm(null);
    setUninstalling(true);

    try {
      if (c.type === 'single') {
        const kept = await invoke('uninstall_app', {
          appId: c.app.id, removeData: c.removeData, installation: c.app.installation,
        });
        setSuccessMsg(`${c.app.name || c.app.id} uninstalled.${dataNote(c.removeData, kept)}`);
        if (selected && appKey(selected) === appKey(c.app)) setSelected(null);

        // After "Application Only" uninstall, check if user data remains
        if (!c.removeData) {
          const orphan = await invoke('check_orphaned_data', { appId: c.app.id }).catch(() => null);
          if (orphan) {
            setOrphanPrompt({
              appId:   orphan.id,
              appName: c.app.name || c.app.id,
              size:    orphan.size,
            });
          }
        }

      } else {
        const systemIds = checkedApps.filter(a => a.installation !== 'user').map(a => a.id);
        const userIds   = checkedApps.filter(a => a.installation === 'user').map(a => a.id);
        const count = checkedApps.length;
        const kept = await invoke('uninstall_batch', {
          systemIds, userIds, removeData: c.removeData,
        });
        setSuccessMsg(
          `${count} app${count > 1 ? 's' : ''} uninstalled.${dataNote(c.removeData, kept)}`
        );
        if (selected && checked.has(appKey(selected))) setSelected(null);
        setChecked(new Set());
        // Batch always prompts for data removal upfront — no orphan check needed here
      }

      await load();
    } catch (e) {
      setError(extractError(e));
    } finally {
      setUninstalling(false);
    }
  };

  const handleRemoveOrphan = async () => {
    if (!orphanPrompt) return;
    setRemovingOrphan(true);
    try {
      await invoke('remove_orphaned_data', { ids: [orphanPrompt.appId] });
      setSuccessMsg(`${orphanPrompt.appName} uninstalled. User data removed.`);
      setOrphanPrompt(null);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setRemovingOrphan(false);
    }
  };

  return (
    <div className="installed-page">

      <div className="page-header">
        <h1>Installed</h1>
        <span className="app-count">{apps.length} apps</span>
      </div>

      <div className="search-bar">
        <input
          type="text"
          placeholder="Search installed apps…"
          value={search}
          onChange={e => setSearch(e.target.value)}
          className="search-input"
        />
      </div>

      {error      && <div className="error-banner">{error}</div>}
      {successMsg && <div className="success-banner">{successMsg}</div>}

      {/* Post-uninstall orphan data prompt */}
      {orphanPrompt && !removingOrphan && (
        <div className="orphan-prompt">
          <div className="orphan-prompt-text">
            User data for <strong>{orphanPrompt.appName}</strong> remains in ~/.var/app
            {orphanPrompt.size > 0 && ` (${formatSize(orphanPrompt.size)})`}.
            Remove it?
          </div>
          <div className="orphan-prompt-actions">
            <button
              className="btn btn-destructive-outline"
              onClick={handleRemoveOrphan}
            >
              Remove Data
            </button>
            <button
              className="btn btn-secondary"
              onClick={() => setOrphanPrompt(null)}
            >
              Keep
            </button>
          </div>
        </div>
      )}

      {/* Batch action bar */}
      {checked.size > 0 && !uninstalling && (
        <div className="batch-action-bar">
          <span className="batch-count">
            {checked.size} app{checked.size > 1 ? 's' : ''} selected
            {checkedSize > 0 && ` — ${formatSize(checkedSize)}`}
          </span>
          <div className="batch-actions">
            <button
              className="btn btn-destructive-outline"
              onClick={() => handleBatchUninstall(false)}
            >
              Uninstall Selected
            </button>
            <button
              className="btn btn-destructive"
              onClick={() => handleBatchUninstall(true)}
            >
              Uninstall + Remove Data
            </button>
          </div>
        </div>
      )}

      {uninstalling && (
        <div className="op-status-bar">
          <Spinner />
          <span>Uninstalling…</span>
        </div>
      )}

      <div className="installed-layout">

        <div className="app-list">
          {loading && <div className="state-msg">Loading…</div>}
          {!loading && filtered.length === 0 && (
            <div className="state-msg">No apps found.</div>
          )}
          {filtered.map(app => (
            <div
              key={appKey(app)}
              className={`app-row ${selected && appKey(selected) === appKey(app) ? 'active' : ''} ${checked.has(appKey(app)) ? 'app-row-checked' : ''}`}
              onClick={() => setSelected(app)}
            >
              <div className="app-row-checkbox" onClick={e => toggleCheck(e, appKey(app))}>
                <input
                  type="checkbox"
                  checked={checked.has(appKey(app))}
                  onChange={() => {}}
                  tabIndex={-1}
                />
              </div>
              <div className="app-row-body">
                <div className="app-row-name">
                  {app.name || app.id}
                  {app.installation === 'user' && <span className="user-badge">User</span>}
                </div>
                <div className="app-row-meta">
                  <span className="app-row-version">{app.version || '—'}</span>
                  <span className="app-row-size">{formatSize(app.install_size)}</span>
                </div>
                {app.eol && <span className="eol-badge">EOL</span>}
              </div>
            </div>
          ))}
        </div>

        <div className="detail-panel">
          {!selected ? (
            <div className="detail-empty">Select an app to view details</div>
          ) : (
            <div className="detail-content">
              <div className="detail-name">{selected.name || selected.id}</div>
              <div className="detail-id">{selected.id}</div>

              <div className="detail-grid">
                <div className="detail-label">Version</div>
                <div className="detail-value">{selected.version || '—'}</div>

                <div className="detail-label">Branch</div>
                <div className="detail-value">{selected.branch || '—'}</div>

                <div className="detail-label">Arch</div>
                <div className="detail-value">{selected.arch || '—'}</div>

                <div className="detail-label">Installation</div>
                <div className="detail-value">{installationLabel(selected)}</div>

                <div className="detail-label">Origin</div>
                <div className="detail-value">{selected.origin || '—'}</div>

                <div className="detail-label">Size</div>
                <div className="detail-value">{formatSize(selected.install_size)}</div>

                <div className="detail-label">Commit</div>
                <div className="detail-value detail-commit">{selected.commit?.slice(0, 12) || '—'}</div>

                {selected.eol && <>
                  <div className="detail-label">Status</div>
                  <div className="detail-value eol-text">End of life: {selected.eol}</div>
                </>}
              </div>

              {uninstalling && (
                <div className="op-status-bar op-status-inline">
                  <Spinner />
                  <span>Uninstalling {selected.name || selected.id}…</span>
                </div>
              )}

              <div className="detail-actions detail-actions-stack">
                <button
                  className="btn btn-destructive"
                  onClick={() => handleUninstall(false)}
                  disabled={uninstalling}
                >
                  {uninstalling ? <><Spinner /> Uninstalling…</> : 'Uninstall Application Only'}
                </button>
                <button
                  className="btn btn-destructive-outline"
                  onClick={() => handleUninstall(true)}
                  disabled={uninstalling}
                >
                  Uninstall Application + User Data
                </button>
              </div>
            </div>
          )}
        </div>
      </div>

      {confirm?.type === 'single' && (
        <ConfirmDialog
          title={`Uninstall ${confirm.app.name || confirm.app.id}?`}
          message={confirm.removeData
            ? `Remove ${confirm.app.name || confirm.app.id} (${installationLabel(confirm.app)}) and all user data?\n\nApp size: ${formatSize(confirm.app.install_size)}\n\nThis cannot be undone.${userNote([confirm.app])}`
            : `Remove ${confirm.app.name || confirm.app.id} (${installationLabel(confirm.app)})?\n\nApp size: ${formatSize(confirm.app.install_size)}\n\nUser data in ~/.var/app will be kept.${userNote([confirm.app])}`}
          onConfirm={confirmUninstall}
          onCancel={() => setConfirm(null)}
          destructive
        />
      )}

      {confirm?.type === 'batch' && (
        <ConfirmDialog
          title={`Uninstall ${checkedApps.length} app${checkedApps.length > 1 ? 's' : ''}?`}
          message={
            (confirm.removeData
              ? `Remove the following apps and all user data?\n\n`
              : `Remove the following apps?\n\n`) +
            checkedApps.map(a => `• ${a.name || a.id} (${installationLabel(a)})`).join('\n') +
            `\n\nTotal size: ${formatSize(checkedSize)}` +
            (confirm.removeData ? '\n\nThis cannot be undone.' : '\n\nUser data in ~/.var/app will be kept.') +
            userNote(checkedApps)
          }
          onConfirm={confirmUninstall}
          onCancel={() => setConfirm(null)}
          destructive
        />
      )}
    </div>
  );
}
