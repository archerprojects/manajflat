// ManajFlat — pages/PermissionsPage.jsx
// Version 1.0.3 — Tuesday 8 December 2026
// Per-app and global Flatpak permission editor.
// Reads app metadata merged with user overrides. Writes to ~/.local/share/flatpak/overrides/.
// App defaults shown in muted style. User grants shown active. User revokes shown struck.

import { useState, useEffect, useCallback } from 'react';
import { invoke } from '@tauri-apps/api/core';
import ConfirmDialog from '../components/shared/ConfirmDialog';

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

// ── Permission source badge ────────────────────────────────────────────────────

function SourceBadge({ source }) {
  if (source === 'app_default') return null;
  if (source === 'user_granted') return <span className="perm-badge perm-granted">Added</span>;
  if (source === 'user_revoked') return <span className="perm-badge perm-revoked">Revoked</span>;
  return null;
}

// ── Toggle row — for shared, sockets, devices, features, persistent ───────────

function ToggleRow({ item, label, onToggle, saving }) {
  const revoked  = item.source === 'user_revoked';
  const isActive = !revoked;

  return (
    <div className={`perm-row ${revoked ? 'perm-row-revoked' : ''}`}>
      <div className="perm-row-left">
        <button
          className={`perm-toggle ${isActive ? 'perm-toggle-on' : 'perm-toggle-off'}`}
          onClick={() => onToggle(item, !isActive)}
          disabled={saving}
          title={isActive ? 'Revoke permission' : 'Grant permission'}
        >
          {saving ? <Spinner /> : isActive ? 'On' : 'Off'}
        </button>
        <span className={`perm-key ${revoked ? 'perm-key-revoked' : ''}`}>
          {label || item.key}
        </span>
        <SourceBadge source={item.source} />
      </div>
    </div>
  );
}

// ── Filesystem row ─────────────────────────────────────────────────────────────

function FilesystemRow({ entry, onRemove, saving }) {
  const revoked = entry.source === 'user_revoked';
  return (
    <div className={`perm-row ${revoked ? 'perm-row-revoked' : ''}`}>
      <div className="perm-row-left">
        <span className={`perm-key perm-path ${revoked ? 'perm-key-revoked' : ''}`}>
          {entry.path}
        </span>
        {!revoked && (
          <span className="perm-access-badge">{entry.access}</span>
        )}
        <SourceBadge source={entry.source} />
      </div>
      <button
        className="perm-remove-btn"
        onClick={() => onRemove(entry)}
        disabled={saving}
        title="Remove filesystem permission"
      >
        ✕
      </button>
    </div>
  );
}

// ── Bus policy row ─────────────────────────────────────────────────────────────

const BUS_POLICIES = ['talk', 'own', 'subscribe', 'see'];

function BusPolicyRow({ policy, onPolicyChange, onRemove, saving }) {
  return (
    <div className="perm-row">
      <div className="perm-row-left">
        <span className="perm-key perm-bus-name">{policy.name}</span>
        <SourceBadge source={policy.source} />
      </div>
      <div className="perm-row-right">
        <select
          className="perm-select"
          value={policy.policy}
          onChange={e => onPolicyChange(policy, e.target.value)}
          disabled={saving}
        >
          {BUS_POLICIES.map(p => (
            <option key={p} value={p}>{p}</option>
          ))}
        </select>
        <button
          className="perm-remove-btn"
          onClick={() => onRemove(policy)}
          disabled={saving}
          title="Remove bus policy"
        >
          ✕
        </button>
      </div>
    </div>
  );
}

// ── Environment variable row ───────────────────────────────────────────────────

function EnvVarRow({ envVar, onEdit, onRemove, saving }) {
  return (
    <div className="perm-row">
      <div className="perm-row-left perm-env-left">
        <span className="perm-env-key">{envVar.key}</span>
        <span className="perm-env-eq">=</span>
        <span className="perm-env-val">{envVar.value || <em>unset</em>}</span>
        <SourceBadge source={envVar.source} />
      </div>
      <div className="perm-row-right">
        <button className="perm-edit-btn" onClick={() => onEdit(envVar)} disabled={saving}>Edit</button>
        <button className="perm-remove-btn" onClick={() => onRemove(envVar)} disabled={saving}>✕</button>
      </div>
    </div>
  );
}

// ── Add forms ──────────────────────────────────────────────────────────────────

function AddFilesystemForm({ onAdd, onCancel }) {
  const [path, setPath]     = useState('');
  const [access, setAccess] = useState('rw');
  const [err, setErr]       = useState(null);

  const submit = () => {
    if (!path.trim()) { setErr('Path is required.'); return; }
    onAdd(path.trim(), access);
  };

  return (
    <div className="perm-add-form">
      {err && <div className="perm-add-error">{err}</div>}
      <div className="perm-add-row">
        <input
          className="perm-add-input"
          placeholder="e.g. ~/Documents or /media"
          value={path}
          onChange={e => setPath(e.target.value)}
          onKeyDown={e => e.key === 'Enter' && submit()}
          autoFocus
        />
        <select className="perm-select" value={access} onChange={e => setAccess(e.target.value)}>
          <option value="rw">Read-Write</option>
          <option value="ro">Read-Only</option>
          <option value="create">Create</option>
        </select>
        <button className="btn btn-primary btn-sm" onClick={submit}>Add</button>
        <button className="btn btn-secondary btn-sm" onClick={onCancel}>Cancel</button>
      </div>
    </div>
  );
}

function AddBusPolicyForm({ onAdd, onCancel }) {
  const [name, setName]     = useState('');
  const [policy, setPolicy] = useState('talk');
  const [err, setErr]       = useState(null);

  const submit = () => {
    if (!name.trim()) { setErr('Name is required.'); return; }
    onAdd(name.trim(), policy);
  };

  return (
    <div className="perm-add-form">
      {err && <div className="perm-add-error">{err}</div>}
      <div className="perm-add-row">
        <input
          className="perm-add-input"
          placeholder="e.g. org.freedesktop.Notifications"
          value={name}
          onChange={e => setName(e.target.value)}
          onKeyDown={e => e.key === 'Enter' && submit()}
          autoFocus
        />
        <select className="perm-select" value={policy} onChange={e => setPolicy(e.target.value)}>
          {BUS_POLICIES.map(p => <option key={p} value={p}>{p}</option>)}
        </select>
        <button className="btn btn-primary btn-sm" onClick={submit}>Add</button>
        <button className="btn btn-secondary btn-sm" onClick={onCancel}>Cancel</button>
      </div>
    </div>
  );
}

function AddEnvVarForm({ initial, onAdd, onCancel }) {
  const [key, setKey]     = useState(initial?.key || '');
  const [value, setValue] = useState(initial?.value || '');
  const [err, setErr]     = useState(null);

  const submit = () => {
    if (!key.trim()) { setErr('Key is required.'); return; }
    onAdd(key.trim(), value);
  };

  return (
    <div className="perm-add-form">
      {err && <div className="perm-add-error">{err}</div>}
      <div className="perm-add-row">
        <input
          className="perm-add-input perm-add-input-sm"
          placeholder="KEY"
          value={key}
          onChange={e => setKey(e.target.value)}
          disabled={!!initial}
          autoFocus={!initial}
        />
        <span className="perm-env-eq">=</span>
        <input
          className="perm-add-input"
          placeholder="value (empty = unset in sandbox)"
          value={value}
          onChange={e => setValue(e.target.value)}
          onKeyDown={e => e.key === 'Enter' && submit()}
          autoFocus={!!initial}
        />
        <button className="btn btn-primary btn-sm" onClick={submit}>
          {initial ? 'Save' : 'Add'}
        </button>
        <button className="btn btn-secondary btn-sm" onClick={onCancel}>Cancel</button>
      </div>
    </div>
  );
}

// ── Permission section ─────────────────────────────────────────────────────────

function PermSection({ title, children, onAdd, addLabel }) {
  return (
    <div className="perm-section">
      <div className="perm-section-header">
        <span className="perm-section-title">{title}</span>
        {onAdd && (
          <button className="perm-add-btn" onClick={onAdd}>{addLabel || '+ Add'}</button>
        )}
      </div>
      <div className="perm-section-body">
        {children}
      </div>
    </div>
  );
}

// ── Known permission labels ────────────────────────────────────────────────────

const SHARED_LABELS   = { network: 'Network access', ipc: 'IPC (inter-process communication)' };
const SOCKET_LABELS   = { x11: 'X11 display', wayland: 'Wayland display', 'fallback-x11': 'X11 fallback',
                          pulseaudio: 'PulseAudio (sound)', 'session-bus': 'Session D-Bus', 'system-bus': 'System D-Bus',
                          'ssh-auth': 'SSH agent', pcsc: 'Smart card (PC/SC)', cups: 'CUPS printing' };
const DEVICE_LABELS   = { dri: 'GPU (DRI)', kvm: 'KVM virtualisation', shm: 'Shared memory (/dev/shm)', all: 'All devices' };
const FEATURE_LABELS  = { devel: 'Development (ptrace/perf)', multiarch: 'Multiarch', bluetooth: 'Bluetooth',
                          canbus: 'CAN bus', 'per-app-dev-shm': 'Per-app /dev/shm' };

function labelFor(key, labelMap) {
  return labelMap[key] || key;
}

// ── Main permissions editor ────────────────────────────────────────────────────

function PermissionsEditor({ appId, isGlobal, onResetDone }) {
  const [perms, setPerms]       = useState(null);
  const [loading, setLoading]   = useState(true);
  const [error, setError]       = useState(null);
  const [saving, setSaving]     = useState(false);
  const [confirmReset, setConfirmReset] = useState(false);

  // Add form state
  const [addingFs, setAddingFs]   = useState(false);
  const [addingSess, setAddingSess] = useState(false);
  const [addingSys, setAddingSys]   = useState(false);
  const [editingEnv, setEditingEnv] = useState(null); // null | { key, value } | 'new'
  const [addingCustom, setAddingCustom] = useState(null); // category key for adding known perms

  const load = useCallback(async () => {
    setLoading(true);
    setError(null);
    try {
      const data = isGlobal
        ? await invoke('get_global_permissions')
        : await invoke('get_app_permissions', { appId });
      setPerms(data);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setLoading(false);
    }
  }, [appId, isGlobal]);

  useEffect(() => { load(); }, [load]);

  const withSave = async (fn) => {
    setSaving(true);
    try {
      await fn();
      await load();
    } catch (e) {
      setError(extractError(e));
    } finally {
      setSaving(false);
    }
  };

  const handleToggle = (category, item, enabled) => {
    // Determine action based on current source and desired state
    let action;
    if (enabled) {
      action = item.source === 'user_revoked' ? 'restore' : 'grant';
    } else {
      action = item.source === 'app_default' ? 'revoke' : 'restore';
    }
    return withSave(() =>
      invoke('set_permission', {
        appId: isGlobal ? 'global' : appId,
        section: 'Context',
        key: category,
        value: item.key,
        action,
      })
    );
  };

  const handleAddKnownPerm = (category, value) => withSave(async () => {
    await invoke('set_permission', {
      appId: isGlobal ? 'global' : appId,
      section: 'Context',
      key: category,
      value,
      action: 'grant',
    });
    setAddingCustom(null);
  });

  const handleAddFilesystem = (path, access) => withSave(async () => {
    await invoke('add_filesystem', { appId: isGlobal ? 'global' : appId, path, access });
    setAddingFs(false);
  });

  const handleRemoveFilesystem = (entry) => withSave(() =>
    invoke('remove_filesystem', {
      appId: isGlobal ? 'global' : appId,
      path: entry.path,
      action: entry.source === 'app_default' ? 'revoke' : 'remove',
    })
  );

  const handleBusPolicyChange = (bus, policy, newPolicy) => withSave(() =>
    invoke('set_bus_policy', {
      appId: isGlobal ? 'global' : appId,
      bus,
      name: policy.name,
      policy: newPolicy,
    })
  );

  const handleRemoveBusPolicy = (bus, policy) => withSave(() =>
    invoke('set_bus_policy', {
      appId: isGlobal ? 'global' : appId,
      bus,
      name: policy.name,
      policy: 'none',
    })
  );

  const handleAddBusPolicy = (bus, name, policy) => withSave(async () => {
    await invoke('set_bus_policy', { appId: isGlobal ? 'global' : appId, bus, name, policy });
    bus === 'session' ? setAddingSess(false) : setAddingSys(false);
  });

  const handleSetEnv = (key, value) => withSave(async () => {
    await invoke('set_env_var', { appId: isGlobal ? 'global' : appId, key, value });
    setEditingEnv(null);
  });

  const handleRemoveEnv = (envVar) => withSave(() =>
    invoke('set_env_var', { appId: isGlobal ? 'global' : appId, key: envVar.key, value: null })
  );

  const handleReset = () => withSave(async () => {
    await invoke('reset_app_permissions', { appId: isGlobal ? 'global' : appId });
    setConfirmReset(false);
    if (onResetDone) onResetDone();
  });

  if (loading) return <div className="state-msg">Loading permissions…</div>;
  if (error)   return <div className="error-banner">{error}</div>;
  if (!perms)  return null;

  const effectiveId = isGlobal ? 'global' : appId;

  // All known values for simple categories — for "Add" dropdowns
  const knownShared   = Object.keys(SHARED_LABELS).filter(k => !perms.shared.find(i => i.key === k));
  const knownSockets  = Object.keys(SOCKET_LABELS).filter(k => !perms.sockets.find(i => i.key === k));
  const knownDevices  = Object.keys(DEVICE_LABELS).filter(k => !perms.devices.find(i => i.key === k));
  const knownFeatures = Object.keys(FEATURE_LABELS).filter(k => !perms.features.find(i => i.key === k));

  return (
    <div className="perm-editor">

      {/* Header */}
      <div className="perm-editor-header">
        {perms.has_override && (
          <button
            className="btn btn-secondary btn-sm"
            onClick={() => setConfirmReset(true)}
            disabled={saving}
          >
            Reset to Defaults
          </button>
        )}
      </div>

      {saving && (
        <div className="op-status-bar">
          <Spinner />
          <span>Saving…</span>
        </div>
      )}

      {/* Shared */}
      <PermSection
        title="Shared Resources"
        onAdd={knownShared.length > 0 ? () => setAddingCustom('shared') : null}
        addLabel="+ Add"
      >
        {addingCustom === 'shared' && (
          <div className="perm-add-form">
            <div className="perm-add-row">
              {knownShared.map(k => (
                <button key={k} className="btn btn-secondary btn-sm" onClick={() => handleAddKnownPerm('shared', k)}>
                  {labelFor(k, SHARED_LABELS)}
                </button>
              ))}
              <button className="btn btn-secondary btn-sm" onClick={() => setAddingCustom(null)}>Cancel</button>
            </div>
          </div>
        )}
        {perms.shared.length === 0 && addingCustom !== 'shared' && (
          <div className="perm-empty">No shared resource permissions.</div>
        )}
        {perms.shared.map(item => (
          <ToggleRow
            key={item.key}
            item={item}
            label={labelFor(item.key, SHARED_LABELS)}
            onToggle={(_, enabled) => handleToggle('shared', item, enabled)}
            saving={saving}
          />
        ))}
      </PermSection>

      {/* Sockets */}
      <PermSection
        title="Sockets"
        onAdd={knownSockets.length > 0 ? () => setAddingCustom('sockets') : null}
      >
        {addingCustom === 'sockets' && (
          <div className="perm-add-form">
            <div className="perm-add-row perm-add-row-wrap">
              {knownSockets.map(k => (
                <button key={k} className="btn btn-secondary btn-sm" onClick={() => handleAddKnownPerm('sockets', k)}>
                  {labelFor(k, SOCKET_LABELS)}
                </button>
              ))}
              <button className="btn btn-secondary btn-sm" onClick={() => setAddingCustom(null)}>Cancel</button>
            </div>
          </div>
        )}
        {perms.sockets.length === 0 && addingCustom !== 'sockets' && (
          <div className="perm-empty">No socket permissions.</div>
        )}
        {perms.sockets.map(item => (
          <ToggleRow
            key={item.key}
            item={item}
            label={labelFor(item.key, SOCKET_LABELS)}
            onToggle={(_, enabled) => handleToggle('sockets', item, enabled)}
            saving={saving}
          />
        ))}
      </PermSection>

      {/* Devices */}
      <PermSection
        title="Devices"
        onAdd={knownDevices.length > 0 ? () => setAddingCustom('devices') : null}
      >
        {addingCustom === 'devices' && (
          <div className="perm-add-form">
            <div className="perm-add-row">
              {knownDevices.map(k => (
                <button key={k} className="btn btn-secondary btn-sm" onClick={() => handleAddKnownPerm('devices', k)}>
                  {labelFor(k, DEVICE_LABELS)}
                </button>
              ))}
              <button className="btn btn-secondary btn-sm" onClick={() => setAddingCustom(null)}>Cancel</button>
            </div>
          </div>
        )}
        {perms.devices.length === 0 && addingCustom !== 'devices' && (
          <div className="perm-empty">No device permissions.</div>
        )}
        {perms.devices.map(item => (
          <ToggleRow
            key={item.key}
            item={item}
            label={labelFor(item.key, DEVICE_LABELS)}
            onToggle={(_, enabled) => handleToggle('devices', item, enabled)}
            saving={saving}
          />
        ))}
      </PermSection>

      {/* Features */}
      <PermSection
        title="Features"
        onAdd={knownFeatures.length > 0 ? () => setAddingCustom('features') : null}
      >
        {addingCustom === 'features' && (
          <div className="perm-add-form">
            <div className="perm-add-row perm-add-row-wrap">
              {knownFeatures.map(k => (
                <button key={k} className="btn btn-secondary btn-sm" onClick={() => handleAddKnownPerm('features', k)}>
                  {labelFor(k, FEATURE_LABELS)}
                </button>
              ))}
              <button className="btn btn-secondary btn-sm" onClick={() => setAddingCustom(null)}>Cancel</button>
            </div>
          </div>
        )}
        {perms.features.length === 0 && addingCustom !== 'features' && (
          <div className="perm-empty">No feature permissions.</div>
        )}
        {perms.features.map(item => (
          <ToggleRow
            key={item.key}
            item={item}
            label={labelFor(item.key, FEATURE_LABELS)}
            onToggle={(_, enabled) => handleToggle('features', item, enabled)}
            saving={saving}
          />
        ))}
      </PermSection>

      {/* Filesystems */}
      <PermSection
        title="Filesystem Access"
        onAdd={() => setAddingFs(true)}
        addLabel="+ Add Path"
      >
        {addingFs && (
          <AddFilesystemForm
            onAdd={handleAddFilesystem}
            onCancel={() => setAddingFs(false)}
          />
        )}
        {perms.filesystems.length === 0 && !addingFs && (
          <div className="perm-empty">No filesystem permissions.</div>
        )}
        {perms.filesystems.map(entry => (
          <FilesystemRow
            key={entry.path}
            entry={entry}
            onRemove={handleRemoveFilesystem}
            saving={saving}
          />
        ))}
      </PermSection>

      {/* Persistent */}
      <PermSection title="Persistent Storage">
        {perms.persistent.length === 0 && (
          <div className="perm-empty">No persistent storage permissions.</div>
        )}
        {perms.persistent.map(item => (
          <ToggleRow
            key={item.key}
            item={item}
            onToggle={(_, enabled) => handleToggle('persistent', item, enabled)}
            saving={saving}
          />
        ))}
      </PermSection>

      {/* Session Bus */}
      <PermSection
        title="Session Bus Policy"
        onAdd={() => setAddingSess(true)}
        addLabel="+ Add Rule"
      >
        {addingSess && (
          <AddBusPolicyForm
            onAdd={(name, policy) => handleAddBusPolicy('session', name, policy)}
            onCancel={() => setAddingSess(false)}
          />
        )}
        {perms.session_bus.length === 0 && !addingSess && (
          <div className="perm-empty">No session bus policies.</div>
        )}
        {perms.session_bus.map(policy => (
          <BusPolicyRow
            key={policy.name}
            policy={policy}
            onPolicyChange={(p, newPolicy) => handleBusPolicyChange('session', p, newPolicy)}
            onRemove={(p) => handleRemoveBusPolicy('session', p)}
            saving={saving}
          />
        ))}
      </PermSection>

      {/* System Bus */}
      <PermSection
        title="System Bus Policy"
        onAdd={() => setAddingSys(true)}
        addLabel="+ Add Rule"
      >
        {addingSys && (
          <AddBusPolicyForm
            onAdd={(name, policy) => handleAddBusPolicy('system', name, policy)}
            onCancel={() => setAddingSys(false)}
          />
        )}
        {perms.system_bus.length === 0 && !addingSys && (
          <div className="perm-empty">No system bus policies.</div>
        )}
        {perms.system_bus.map(policy => (
          <BusPolicyRow
            key={policy.name}
            policy={policy}
            onPolicyChange={(p, newPolicy) => handleBusPolicyChange('system', p, newPolicy)}
            onRemove={(p) => handleRemoveBusPolicy('system', p)}
            saving={saving}
          />
        ))}
      </PermSection>

      {/* Environment */}
      <PermSection
        title="Environment Variables"
        onAdd={() => setEditingEnv('new')}
        addLabel="+ Add Variable"
      >
        {editingEnv === 'new' && (
          <AddEnvVarForm
            onAdd={handleSetEnv}
            onCancel={() => setEditingEnv(null)}
          />
        )}
        {perms.environment.length === 0 && !editingEnv && (
          <div className="perm-empty">No environment variable overrides.</div>
        )}
        {perms.environment.map(envVar => (
          editingEnv?.key === envVar.key ? (
            <AddEnvVarForm
              key={envVar.key}
              initial={envVar}
              onAdd={handleSetEnv}
              onCancel={() => setEditingEnv(null)}
            />
          ) : (
            <EnvVarRow
              key={envVar.key}
              envVar={envVar}
              onEdit={setEditingEnv}
              onRemove={handleRemoveEnv}
              saving={saving}
            />
          )
        ))}
      </PermSection>

      {confirmReset && (
        <ConfirmDialog
          title="Reset permissions?"
          message={`Reset all permission overrides for ${isGlobal ? 'global' : appId}?\n\nThis removes your override file and restores app defaults.`}
          onConfirm={handleReset}
          onCancel={() => setConfirmReset(false)}
          destructive
        />
      )}
    </div>
  );
}

// ── Main page ──────────────────────────────────────────────────────────────────

export default function PermissionsPage() {
  const [apps, setApps]         = useState([]);
  const [loading, setLoading]   = useState(true);
  const [error, setError]       = useState(null);
  const [selected, setSelected] = useState(null); // { id, name } | 'global'
  const [search, setSearch]     = useState('');

  const load = async () => {
    setLoading(true);
    setError(null);
    try {
      // System-wide apps only — per-user apps are not covered by this page yet.
      const list = (await invoke('list_installed')).filter(a => a.installation === 'system');
      list.sort((a, b) => a.name.localeCompare(b.name));
      setApps(list);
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

  const selectedId   = selected === 'global' ? null : selected?.id;
  const selectedName = selected === 'global' ? 'Global Overrides' : selected?.name || selected?.id;

  return (
    <div className="permissions-page">

      <div className="page-header">
        <h1>Permissions</h1>
      </div>

      {error && <div className="error-banner">{error}</div>}

      <div className="installed-layout">

        {/* App list */}
        <div className="app-list">
          {/* Global override entry — always at top */}
          <div
            className={`app-row perm-global-row ${selected === 'global' ? 'active' : ''}`}
            onClick={() => setSelected('global')}
          >
            <div className="app-row-body">
              <div className="app-row-name">Global Overrides</div>
              <div className="app-row-meta">
                <span className="app-row-version">Applies to all apps</span>
              </div>
            </div>
          </div>

          <div className="perm-list-divider" />

          <div className="perm-search-wrap">
            <input
              type="text"
              className="search-input"
              placeholder="Search apps…"
              value={search}
              onChange={e => setSearch(e.target.value)}
            />
          </div>

          {loading && <div className="state-msg">Loading…</div>}
          {filtered.map(app => (
            <div
              key={app.id}
              className={`app-row ${selected?.id === app.id ? 'active' : ''}`}
              onClick={() => setSelected(app)}
            >
              <div className="app-row-body">
                <div className="app-row-name">{app.name || app.id}</div>
                <div className="app-row-meta">
                  <span className="app-row-version">{app.id}</span>
                </div>
              </div>
            </div>
          ))}
        </div>

        {/* Permission editor */}
        <div className="detail-panel perm-detail">
          {!selected ? (
            <div className="detail-empty">Select an app to edit permissions</div>
          ) : (
            <div className="detail-content perm-detail-content">
              <div className="detail-name">{selectedName}</div>
              {selected !== 'global' && (
                <div className="detail-id">{selected.id}</div>
              )}
              <PermissionsEditor
                appId={selected === 'global' ? 'global' : selected.id}
                isGlobal={selected === 'global'}
                onResetDone={() => {/* permissions reloaded inside editor */}}
              />
            </div>
          )}
        </div>
      </div>
    </div>
  );
}
