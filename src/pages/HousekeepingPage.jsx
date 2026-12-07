// ManajFlat — pages/HousekeepingPage.jsx
// Version 1.0.3 — Tuesday 8 December 2026
// Unused runtimes from the system-wide and per-user installations (User badge).
// Unused runtime cleanup, disk usage breakdown, orphaned data scanner, and repair.
// Orphaned data tab uses deliberate checkbox selection — no silent mass delete.

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import ConfirmDialog from '../components/shared/ConfirmDialog';

function formatSize(bytes) {
  if (!bytes) return '—';
  if (bytes >= 1073741824) return (bytes / 1073741824).toFixed(1) + ' GB';
  if (bytes >= 1048576)    return (bytes / 1048576).toFixed(1) + ' MB';
  return (bytes / 1024).toFixed(0) + ' KB';
}

function totalSize(items, key = 'size') {
  return items.reduce((sum, i) => sum + (i[key] || 0), 0);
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

export default function HousekeepingPage() {
  const [tab, setTab] = useState('runtimes');

  // Runtimes tab
  const [runtimes, setRuntimes]               = useState([]);
  const [runtimesLoading, setRuntimesLoading] = useState(false);
  const [runtimesError, setRuntimesError]     = useState(null);
  const [confirmClean, setConfirmClean]       = useState(false);
  const [cleaning, setCleaning]               = useState(false);
  const [cleanResult, setCleanResult]         = useState(null);

  // Disk tab
  const [diskUsage, setDiskUsage]     = useState([]);
  const [diskLoading, setDiskLoading] = useState(false);
  const [diskError, setDiskError]     = useState(null);
  const [diskSort, setDiskSort]       = useState('total_size');

  // Orphaned data tab
  const [orphans, setOrphans]                 = useState([]);
  const [orphansLoading, setOrphansLoading]   = useState(false);
  const [orphansError, setOrphansError]       = useState(null);
  const [orphanChecked, setOrphanChecked]     = useState(new Set());
  const [confirmOrphans, setConfirmOrphans]   = useState(false);
  const [removingOrphans, setRemovingOrphans] = useState(false);
  const [orphanResult, setOrphanResult]       = useState(null);

  // Repair tab
  const [repairRunning, setRepairRunning] = useState(false);
  const [repairResult, setRepairResult]   = useState(null);
  const [repairError, setRepairError]     = useState(null);

  const loadRuntimes = async () => {
    setRuntimesLoading(true);
    setRuntimesError(null);
    setCleanResult(null);
    try {
      setRuntimes(await invoke('list_unused_runtimes'));
    } catch (e) {
      setRuntimesError(extractError(e));
    } finally {
      setRuntimesLoading(false);
    }
  };

  const loadDisk = async () => {
    setDiskLoading(true);
    setDiskError(null);
    try {
      setDiskUsage(await invoke('get_disk_usage'));
    } catch (e) {
      setDiskError(extractError(e));
    } finally {
      setDiskLoading(false);
    }
  };

  const loadOrphans = async () => {
    setOrphansLoading(true);
    setOrphansError(null);
    setOrphanResult(null);
    setOrphanChecked(new Set());
    try {
      setOrphans(await invoke('list_orphaned_data'));
    } catch (e) {
      setOrphansError(extractError(e));
    } finally {
      setOrphansLoading(false);
    }
  };

  useEffect(() => {
    if (tab === 'runtimes') loadRuntimes();
    if (tab === 'disk')     loadDisk();
    if (tab === 'orphans')  loadOrphans();
  }, [tab]);

  const handleClean = async () => {
    setConfirmClean(false);
    setCleaning(true);
    try {
      const result = await invoke('remove_unused_runtimes');
      setCleanResult(result);
      await loadRuntimes();
    } catch (e) {
      setRuntimesError(extractError(e));
    } finally {
      setCleaning(false);
    }
  };

  const toggleOrphan = (e, id) => {
    e.stopPropagation();
    setOrphanChecked(prev => {
      const next = new Set(prev);
      next.has(id) ? next.delete(id) : next.add(id);
      return next;
    });
  };

  const checkedOrphans = orphans.filter(o => orphanChecked.has(o.id));
  const checkedOrphanSize = checkedOrphans.reduce((sum, o) => sum + (o.size || 0), 0);

  const handleRemoveOrphans = async () => {
    setConfirmOrphans(false);
    setRemovingOrphans(true);
    try {
      const ids = checkedOrphans.map(o => o.id);
      const result = await invoke('remove_orphaned_data', { ids });
      setOrphanResult(result);
      await loadOrphans();
    } catch (e) {
      setOrphansError(extractError(e));
    } finally {
      setRemovingOrphans(false);
    }
  };

  const handleRepair = async () => {
    setRepairRunning(true);
    setRepairResult(null);
    setRepairError(null);
    try {
      setRepairResult(await invoke('run_repair'));
    } catch (e) {
      setRepairError(extractError(e));
    } finally {
      setRepairRunning(false);
    }
  };

  const sortedDisk   = [...diskUsage].sort((a, b) => b[diskSort] - a[diskSort]);
  const runtimeTotal = totalSize(runtimes);

  return (
    <div className="housekeeping-page">

      <div className="page-header">
        <h1>Housekeeping</h1>
      </div>

      <div className="hk-tabs">
        {[
          { id: 'runtimes', label: 'Unused Runtimes' },
          { id: 'disk',     label: 'Disk Usage' },
          { id: 'orphans',  label: 'Orphaned Data' },
          { id: 'repair',   label: 'Repair' },
        ].map(t => (
          <button
            key={t.id}
            className={`hk-tab ${tab === t.id ? 'active' : ''}`}
            onClick={() => setTab(t.id)}
          >
            {t.label}
          </button>
        ))}
      </div>

      {/* ── Runtimes tab ── */}
      {tab === 'runtimes' && (
        <div className="hk-section">
          {runtimesError && <div className="error-banner">{runtimesError}</div>}
          {cleanResult && (
            <div className="success-banner">
              ✓ Removed {cleanResult.removed_count} runtime{cleanResult.removed_count !== 1 ? 's' : ''}.
              {cleanResult.space_recovered > 0 && ` Freed ${formatSize(cleanResult.space_recovered)}.`}
            </div>
          )}
          <div className="hk-action-bar">
            <div className="hk-summary">
              {runtimesLoading ? 'Scanning…' : (
                runtimes.length === 0
                  ? 'No unused runtimes found.'
                  : `${runtimes.length} unused runtime${runtimes.length > 1 ? 's' : ''} — ${formatSize(runtimeTotal)} recoverable`
              )}
            </div>
            <button className="btn btn-secondary" onClick={loadRuntimes} disabled={runtimesLoading || cleaning}>
              Refresh
            </button>
            {runtimes.length > 0 && (
              <button
                className="btn btn-destructive"
                onClick={() => setConfirmClean(true)}
                disabled={cleaning || runtimesLoading}
              >
                {cleaning ? <><Spinner /> Removing…</> : 'Remove All'}
              </button>
            )}
          </div>
          {cleaning && (
            <div className="op-status-bar">
              <Spinner />
              <span>Removing {runtimes.length} unused runtime{runtimes.length > 1 ? 's' : ''} — {formatSize(runtimeTotal)} to free…</span>
            </div>
          )}
          <div className="hk-list">
            {runtimes.map(r => (
              <div key={`${r.installation}:${r.id}/${r.arch}/${r.branch}`} className="hk-row">
                <div className="hk-row-name">
                  {r.id}
                  {r.installation === 'user' && <span className="user-badge">User</span>}
                </div>
                <div className="hk-row-meta">
                  <span>{r.branch || '—'}</span>
                  <span className="hk-size">{formatSize(r.size)}</span>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* ── Disk tab ── */}
      {tab === 'disk' && (
        <div className="hk-section">
          {diskError && <div className="error-banner">{diskError}</div>}
          <div className="hk-action-bar">
            <div className="hk-summary">
              {diskLoading ? 'Scanning…' : (
                diskUsage.length === 0 ? 'No data.' :
                `${diskUsage.length} apps — ${formatSize(totalSize(diskUsage, 'total_size'))} total`
              )}
            </div>
            <div className="disk-sort">
              <span className="disk-sort-label">Sort by</span>
              {['total_size', 'app_size', 'data_size'].map(s => (
                <button
                  key={s}
                  className={`disk-sort-btn ${diskSort === s ? 'active' : ''}`}
                  onClick={() => setDiskSort(s)}
                >
                  {s === 'total_size' ? 'Total' : s === 'app_size' ? 'App' : 'Data'}
                </button>
              ))}
            </div>
            <button className="btn btn-secondary" onClick={loadDisk} disabled={diskLoading}>
              Refresh
            </button>
          </div>
          <div className="disk-table">
            <div className="disk-header">
              <span>App</span>
              <span className="disk-col-size">App Files</span>
              <span className="disk-col-size">User Data</span>
              <span className="disk-col-size">Total</span>
            </div>
            {diskLoading && <div className="state-msg">Scanning disk usage…</div>}
            {sortedDisk.map(a => (
              <div key={a.id} className="disk-row">
                <span className="disk-col-name">
                  <span className="disk-app-name">{a.name || a.id}</span>
                  <span className="disk-app-id">{a.id}</span>
                </span>
                <span className="disk-col-size">{formatSize(a.app_size)}</span>
                <span className="disk-col-size">{formatSize(a.data_size)}</span>
                <span className="disk-col-size disk-total">{formatSize(a.total_size)}</span>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* ── Orphaned Data tab ── */}
      {tab === 'orphans' && (
        <div className="hk-section">
          {orphansError && <div className="error-banner">{orphansError}</div>}
          {orphanResult && (
            <div className="success-banner">
              ✓ Removed {orphanResult.removed_count} orphaned director{orphanResult.removed_count !== 1 ? 'ies' : 'y'}.
              {orphanResult.space_recovered > 0 && ` Freed ${formatSize(orphanResult.space_recovered)}.`}
            </div>
          )}

          <div className="hk-action-bar">
            <div className="hk-summary">
              {orphansLoading ? 'Scanning…' : (
                orphans.length === 0
                  ? 'No orphaned data found.'
                  : `${orphans.length} director${orphans.length > 1 ? 'ies' : 'y'} — ${formatSize(totalSize(orphans))} total`
              )}
            </div>
            <button className="btn btn-secondary" onClick={loadOrphans} disabled={orphansLoading || removingOrphans}>
              Refresh
            </button>
          </div>

          {/* Batch action bar — only when items are checked */}
          {orphanChecked.size > 0 && !removingOrphans && (
            <div className="batch-action-bar">
              <span className="batch-count">
                {orphanChecked.size} selected
                {checkedOrphanSize > 0 && ` — ${formatSize(checkedOrphanSize)}`}
              </span>
              <div className="batch-actions">
                <button
                  className="btn btn-destructive"
                  onClick={() => setConfirmOrphans(true)}
                >
                  Remove Selected
                </button>
              </div>
            </div>
          )}

          {removingOrphans && (
            <div className="op-status-bar">
              <Spinner />
              <span>Removing selected orphaned data…</span>
            </div>
          )}

          <div className="hk-list">
            {orphansLoading && <div className="state-msg">Scanning for orphaned data…</div>}
            {!orphansLoading && orphans.length === 0 && !orphansError && !orphanResult && (
              <div className="state-msg">No orphaned app data found in ~/.var/app</div>
            )}
            {orphans.map(o => (
              <div
                key={o.id}
                className={`hk-row hk-row-selectable ${orphanChecked.has(o.id) ? 'hk-row-checked' : ''}`}
              >
                <div
                  className="hk-row-checkbox"
                  onClick={e => toggleOrphan(e, o.id)}
                >
                  <input
                    type="checkbox"
                    checked={orphanChecked.has(o.id)}
                    onChange={() => {}}
                    tabIndex={-1}
                  />
                </div>
                <div className="hk-row-name">{o.id}</div>
                <div className="hk-row-meta">
                  <span className="hk-size">{formatSize(o.size)}</span>
                </div>
              </div>
            ))}
          </div>
        </div>
      )}

      {/* ── Repair tab ── */}
      {tab === 'repair' && (
        <div className="hk-section repair-section">
          {repairError && <div className="error-banner">{repairError}</div>}
          <div className="repair-description">
            Verifies and repairs the local Flatpak installation. Checks for corrupted
            or missing files and fixes them where possible. Requires administrator authentication.
          </div>
          <button
            className="btn btn-primary"
            onClick={handleRepair}
            disabled={repairRunning}
          >
            {repairRunning ? <><Spinner /> Running repair…</> : 'Run Repair'}
          </button>
          {repairRunning && (
            <div className="op-status-bar">
              <Spinner />
              <span>Repair in progress — checking Flatpak installation integrity…</span>
            </div>
          )}
          {repairResult && (
            <div className={`repair-result ${repairResult.success ? 'repair-ok' : 'repair-fail'}`}>
              <div className="repair-result-status">
                {repairResult.success ? '✓ Repair complete' : '✗ Repair encountered issues'}
              </div>
              {repairResult.output && (
                <pre className="repair-output">{repairResult.output}</pre>
              )}
            </div>
          )}
        </div>
      )}

      {confirmClean && (
        <ConfirmDialog
          title="Remove unused runtimes?"
          message={`Remove ${runtimes.length} unused runtime${runtimes.length > 1 ? 's' : ''} and free ${formatSize(runtimeTotal)}?\n\nApps that depend on these runtimes will stop working.${runtimes.some(r => r.installation === 'system') ? '\n\nSystem-wide runtimes ask for a password; per-user runtimes do not.' : '\n\nPer-user runtimes only — no password needed.'}`}
          onConfirm={handleClean}
          onCancel={() => setConfirmClean(false)}
          destructive
        />
      )}

      {confirmOrphans && (
        <ConfirmDialog
          title={`Remove ${checkedOrphans.length} orphaned director${checkedOrphans.length > 1 ? 'ies' : 'y'}?`}
          message={
            checkedOrphans.map(o => `• ${o.id}`).join('\n') +
            `\n\nTotal: ${formatSize(checkedOrphanSize)}\n\nThis cannot be undone. Reinstalling these apps will start with no saved data.`
          }
          onConfirm={handleRemoveOrphans}
          onCancel={() => setConfirmOrphans(false)}
          destructive
        />
      )}
    </div>
  );
}
