// ManajFlat — pages/RemotesPage.jsx
// Version 1.0.3 — Tuesday 8 December 2026
// Flatpak remote management — list, add, remove, enable/disable.
// Disabling a remote that installed apps/runtimes came from asks first: flatpak
// update then skips them all without saying why.

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import ConfirmDialog from '../components/shared/ConfirmDialog';

function Spinner() {
  return <span className="spinner" aria-label="Working…" />;
}

// Tauri errors arrive as { Flatpak: "message" } or { Io: "..." } objects.
// Extract the inner string rather than JSON.stringify the wrapper.
function extractError(e) {
  if (typeof e === 'string') return e;
  if (e && typeof e === 'object') {
    // Tauri AppError variants serialize as { VariantName: "message" }
    const val = Object.values(e)[0];
    if (val && typeof val === 'string') return val;
    if (e.message) return e.message;
    return JSON.stringify(e);
  }
  return String(e);
}

function plural(n, word) {
  return `${n} ${word}${n === 1 ? '' : 's'}`;
}

// "5 apps · 24 runtimes" — only the non-zero parts.
function refCounts(r) {
  const parts = [];
  if (r.app_count > 0)     parts.push(plural(r.app_count, 'app'));
  if (r.runtime_count > 0) parts.push(plural(r.runtime_count, 'runtime'));
  return parts.join(' · ');
}

function refTotal(r) {
  return (r.app_count || 0) + (r.runtime_count || 0);
}

// "5 apps and 24 runtimes" for sentences.
function refCountsText(r) {
  return refCounts(r).replace(' · ', ' and ');
}

export default function RemotesPage() {
  const [remotes, setRemotes]         = useState([]);
  const [loading, setLoading]         = useState(true);
  const [error, setError]             = useState(null);
  const [successMsg, setSuccessMsg]   = useState(null);
  const [confirm, setConfirm]         = useState(null);
  const [working, setWorking]         = useState(false);
  const [workingName, setWorkingName] = useState(null);

  const [showAdd, setShowAdd] = useState(false);
  const [addName, setAddName] = useState('');
  const [addUrl, setAddUrl]   = useState('');
  const [addError, setAddError] = useState(null);

  const load = async () => {
    setLoading(true);
    setError(null);
    try {
      const list = await invoke('list_remotes');
      setRemotes(list);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => { load(); }, []);

  const handleToggle = (remote) => {
    setSuccessMsg(null);
    setError(null);
    // Disabling a remote that installed items came from: warn first.
    if (remote.enabled && refTotal(remote) > 0) {
      setConfirm({ type: 'disable', remote });
      return;
    }
    doToggle(remote);
  };

  const confirmDisable = () => {
    const { remote } = confirm;
    setConfirm(null);
    doToggle(remote);
  };

  const doToggle = async (remote) => {
    setWorkingName(remote.name);
    setWorking(true);
    setSuccessMsg(null);
    setError(null);
    try {
      await invoke('set_remote_enabled', { name: remote.name, enabled: !remote.enabled });
      setSuccessMsg(`${remote.name} ${remote.enabled ? 'disabled' : 'enabled'}.`);
      await load();
    } catch (e) {
      setError(extractError(e));
    } finally {
      setWorking(false);
      setWorkingName(null);
    }
  };

  const handleRemove = (remote) => {
    setSuccessMsg(null);
    setError(null);
    setConfirm({ type: 'remove', remote });
  };

  const confirmRemove = async () => {
    const { remote } = confirm;
    setConfirm(null);
    setWorkingName(remote.name);
    setWorking(true);
    try {
      await invoke('remove_remote', { name: remote.name });
      setSuccessMsg(`Remote "${remote.name}" removed.`);
      await load();
    } catch (e) {
      setError(extractError(e));
    } finally {
      setWorking(false);
      setWorkingName(null);
    }
  };

  const handleAdd = async () => {
    setAddError(null);
    if (!addName.trim()) { setAddError('Name is required.'); return; }
    if (!addUrl.trim())  { setAddError('URL is required.'); return; }
    setWorking(true);
    setWorkingName(addName.trim());
    try {
      await invoke('add_remote', { name: addName.trim(), url: addUrl.trim() });
      setSuccessMsg(`Remote "${addName.trim()}" added.`);
      setAddName('');
      setAddUrl('');
      setShowAdd(false);
      await load();
    } catch (e) {
      setAddError(extractError(e));
    } finally {
      setWorking(false);
      setWorkingName(null);
    }
  };

  return (
    <div className="remotes-page">

      <div className="page-header">
        <h1>Remotes</h1>
        <span className="app-count">{remotes.length} configured</span>
      </div>

      {error      && <div className="error-banner">{error}</div>}
      {successMsg && <div className="success-banner">{successMsg}</div>}

      {working && workingName && (
        <div className="op-status-bar">
          <Spinner />
          <span>Working on {workingName}…</span>
        </div>
      )}

      <div className="remotes-list">
        {loading && <div className="state-msg">Loading remotes…</div>}
        {!loading && remotes.length === 0 && (
          <div className="state-msg">No remotes configured.</div>
        )}
        {remotes.map(r => (
          <div key={r.name} className={`remote-row ${!r.enabled ? 'remote-disabled' : ''}`}>
            <div className="remote-info">
              <div className="remote-name">
                {r.name}
                {working && workingName === r.name && <Spinner />}
              </div>
              <div className="remote-url">{r.url}</div>
              {refTotal(r) > 0 && (
                <div className="remote-count">
                  {refCounts(r)} installed from this remote
                </div>
              )}
              {!r.enabled && refTotal(r) > 0 && (
                <div className="remote-warning">
                  Disabled — {refCountsText(r)} from this remote get no updates.
                </div>
              )}
            </div>
            <div className="remote-actions">
              <button
                className={`toggle-btn ${r.enabled ? 'toggle-on' : 'toggle-off'}`}
                onClick={() => handleToggle(r)}
                disabled={working}
                title={r.enabled ? 'Disable remote' : 'Enable remote'}
              >
                {r.enabled ? 'Enabled' : 'Disabled'}
              </button>
              <button
                className="btn btn-destructive-outline"
                onClick={() => handleRemove(r)}
                disabled={working}
              >
                Remove
              </button>
            </div>
          </div>
        ))}
      </div>

      <div className="add-remote-section">
        {!showAdd ? (
          <button
            className="btn btn-primary"
            onClick={() => { setShowAdd(true); setSuccessMsg(null); setError(null); }}
          >
            Add Remote
          </button>
        ) : (
          <div className="add-remote-form">
            <div className="add-remote-title">Add Remote</div>
            {addError && <div className="error-banner">{addError}</div>}
            <div className="add-remote-fields">
              <div className="field-group">
                <label className="field-label">Name</label>
                <input
                  type="text"
                  className="search-input"
                  placeholder="e.g. flathub"
                  value={addName}
                  onChange={e => setAddName(e.target.value)}
                />
              </div>
              <div className="field-group">
                <label className="field-label">URL</label>
                <input
                  type="text"
                  className="search-input"
                  placeholder="e.g. https://dl.flathub.org/repo/flathub.flatpakrepo"
                  value={addUrl}
                  onChange={e => setAddUrl(e.target.value)}
                />
              </div>
            </div>
            <div className="add-remote-btns">
              <button className="btn btn-primary" onClick={handleAdd} disabled={working}>
                {working ? <><Spinner /> Adding…</> : 'Add'}
              </button>
              <button
                className="btn btn-secondary"
                onClick={() => { setShowAdd(false); setAddError(null); }}
              >
                Cancel
              </button>
            </div>
          </div>
        )}
      </div>

      {confirm?.type === 'disable' && (
        <ConfirmDialog
          title={`Disable remote "${confirm.remote.name}"?`}
          message={`${refCountsText(confirm.remote)} on this system were installed from ${confirm.remote.name}.\n\nWhile it is disabled, flatpak update skips them all without saying so: no app, runtime or driver (e.g. NVIDIA GL) updates.`}
          onConfirm={confirmDisable}
          onCancel={() => setConfirm(null)}
          destructive
        />
      )}

      {confirm?.type === 'remove' && (
        <ConfirmDialog
          title={`Remove remote "${confirm.remote.name}"?`}
          message={
            refTotal(confirm.remote) > 0
              ? `${refCountsText(confirm.remote)} on this system came from this remote and will remain installed after removal, but will get no updates.\n\nThe remote will be removed from your Flatpak configuration.`
              : `Remove "${confirm.remote.name}" from your Flatpak configuration?`
          }
          onConfirm={confirmRemove}
          onCancel={() => setConfirm(null)}
          destructive
        />
      )}
    </div>
  );
}
