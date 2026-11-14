// ManajFlat — pages/BrowsePage.jsx
// Version 1.0.0 — Saturday 14 November 2026
// Local .flatpak bundles are handled on the Install from File page.
// All Flathub API calls go through Rust backend via invoke — no CSP issues.
// Icons loaded from API-provided URLs (full path) — no hardcoded base URL.
// Verification badges shown on tiles and detail panel.
// Branch selector shown in detail panel when app has more than one branch.

import { useState, useEffect, useRef, createElement } from 'react';
import { invoke } from '@tauri-apps/api/core';

const CATEGORIES = [
  { id: '', label: 'All' },
  { id: 'audiovideo', label: 'Audio & Video' },
  { id: 'development', label: 'Development' },
  { id: 'education', label: 'Education' },
  { id: 'game', label: 'Games' },
  { id: 'graphics', label: 'Graphics' },
  { id: 'network', label: 'Internet' },
  { id: 'office', label: 'Office' },
  { id: 'science', label: 'Science' },
  { id: 'system', label: 'System' },
  { id: 'utility', label: 'Utilities' },
];

function formatSize(bytes) {
  if (!bytes) return null;
  if (bytes >= 1073741824) return (bytes / 1073741824).toFixed(1) + ' GB';
  if (bytes >= 1048576)    return (bytes / 1048576).toFixed(1) + ' MB';
  return (bytes / 1024).toFixed(0) + ' KB';
}

function Spinner() {
  return <span className="spinner" aria-label="Working…" />;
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

// AppStream description markup → React elements. The HTML comes from Flathub,
// so it is never handed to innerHTML. DOMParser builds an inert document (no
// scripts run, nothing loads); only the tags AppStream allows are rebuilt, with
// no attributes. Other elements keep their text; script/style are dropped whole.
const DESC_TAGS = new Set(['p', 'ul', 'ol', 'li', 'em', 'code', 'strong', 'b', 'i', 'br']);
const DESC_DROP = new Set(['script', 'style', 'template', 'iframe', 'object', 'noscript']);

function descriptionNodes(node, keyPrefix = 'd') {
  const out = [];
  node.childNodes.forEach((child, i) => {
    const key = `${keyPrefix}-${i}`;
    if (child.nodeType === Node.TEXT_NODE) {
      out.push(child.textContent);
    } else if (child.nodeType === Node.ELEMENT_NODE) {
      const tag = child.tagName.toLowerCase();
      if (DESC_DROP.has(tag)) return;
      const kids = descriptionNodes(child, key);
      if (DESC_TAGS.has(tag)) {
        out.push(tag === 'br'
          ? createElement('br', { key })
          : createElement(tag, { key }, ...kids));
      } else {
        out.push(...kids);
      }
    }
  });
  return out;
}

function SafeDescription({ html }) {
  const doc = new DOMParser().parseFromString(html, 'text/html');
  return <div className="browse-description">{descriptionNodes(doc.body)}</div>;
}

function AppIcon({ iconUrl, appId, name }) {
  const [err, setErr] = useState(false);
  const src = iconUrl || `https://dl.flathub.org/repo/appstream/x86_64/icons/128x128/${appId}.png`;
  if (err) return <div className="app-icon-fallback">{name?.[0]?.toUpperCase() || '?'}</div>;
  return <img src={src} alt={name} className="app-icon" onError={() => setErr(true)} />;
}

function VerifiedBadge({ verified, method }) {
  if (verified) {
    return (
      <span className="verified-badge" title={`Verified by ${method}`}>
        ✓ Verified
      </span>
    );
  }
  return (
    <span className="unverified-badge" title="This app has not been verified by its developer">
      Unverified
    </span>
  );
}

export default function BrowsePage() {
  const [query, setQuery]                   = useState('');
  const [category, setCategory]             = useState('');
  const [results, setResults]               = useState([]);
  const [loading, setLoading]               = useState(false);
  const [error, setError]                   = useState(null);
  const [selected, setSelected]             = useState(null);       // FlathubApp (basic)
  const [detail, setDetail]                 = useState(null);       // AppDetail (full)
  const [detailLoading, setDetailLoading]   = useState(false);
  const [branches, setBranches]             = useState([]);
  const [selectedBranch, setSelectedBranch] = useState('stable');
  const [branchesLoading, setBranchesLoading] = useState(false);
  const [installing, setInstalling]         = useState(null);
  const [installedIds, setInstalledIds]     = useState(new Set());
  const [installSuccess, setInstallSuccess] = useState(null);
  const debounceRef                         = useRef(null);

  const loadDefault = async () => {
    setLoading(true);
    setError(null);
    try {
      const apps = await invoke('get_recently_added');
      setResults(apps);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setLoading(false);
    }
  };

  const searchApps = async (q, cat) => {
    setLoading(true);
    setError(null);
    try {
      const apps = await invoke('search_flathub', { query: q, category: cat });
      setResults(apps);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setLoading(false);
    }
  };

  useEffect(() => { loadDefault(); }, []);

  useEffect(() => {
    if (debounceRef.current) clearTimeout(debounceRef.current);
    if (!query && !category) {
      debounceRef.current = setTimeout(loadDefault, 300);
    } else {
      debounceRef.current = setTimeout(() => searchApps(query, category), 400);
    }
    return () => clearTimeout(debounceRef.current);
  }, [query, category]);

  const selectApp = async (app) => {
    setSelected(app);
    setDetail(null);
    setInstallSuccess(null);
    setError(null);
    setBranches([]);
    setSelectedBranch('stable');

    // Fetch full detail — pass verification from browse result since appstream doesn't carry it
    setDetailLoading(true);
    try {
      const d = await invoke('get_app_detail', {
        appId: app.app_id,
        verified: app.verified,
        verificationMethod: app.verification_method,
      });
      setDetail(d);
    } catch {
      // Keep basic info if detail fetch fails
    } finally {
      setDetailLoading(false);
    }

    // Fetch branches in parallel
    setBranchesLoading(true);
    try {
      const b = await invoke('get_app_branches', { appId: app.app_id });
      setBranches(b);
      // Default to stable if present, otherwise first branch
      const hasSTable = b.some(br => br.branch === 'stable');
      setSelectedBranch(hasSTable ? 'stable' : (b[0]?.branch || 'stable'));
    } catch {
      setBranches([{ branch: 'stable', download_size: 0, installed_size: 0 }]);
    } finally {
      setBranchesLoading(false);
    }
  };

  const handleInstall = async () => {
    if (!selected) return;
    setInstalling(selected.app_id);
    setError(null);
    setInstallSuccess(null);
    try {
      await invoke('install_app', { appId: selected.app_id, branch: selectedBranch });
      setInstalledIds(prev => new Set([...prev, selected.app_id]));
      setInstallSuccess(selected.name || selected.app_id);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setInstalling(null);
    }
  };

  const activeApp = detail || selected;
  const isInstalled = selected && installedIds.has(selected.app_id);
  const activeBranch = branches.find(b => b.branch === selectedBranch);

  return (
    <div className="browse-page">

      <div className="page-header">
        <h1>Browse Flathub</h1>
        {!loading && results.length > 0 && (
          <span className="app-count">{results.length} apps</span>
        )}
      </div>

      {error      && <div className="error-banner">{error}</div>}

      <div className="browse-search-bar">
        <input
          type="text"
          className="search-input browse-search-input"
          placeholder="Search Flathub…"
          value={query}
          onChange={e => setQuery(e.target.value)}
        />
      </div>

      <div className="category-bar">
        {CATEGORIES.map(c => (
          <button
            key={c.id}
            className={`category-btn ${category === c.id ? 'active' : ''}`}
            onClick={() => setCategory(c.id)}
          >
            {c.label}
          </button>
        ))}
      </div>

      <div className="browse-layout">

        {/* Results grid */}
        <div className="browse-results">
          {loading && <div className="state-msg">Loading…</div>}
          {!loading && results.length === 0 && !error && (
            <div className="state-msg">No results found.</div>
          )}
          <div className="app-grid">
            {results.map(app => (
              <div
                key={app.app_id}
                className={`app-tile ${selected?.app_id === app.app_id ? 'active' : ''}`}
                onClick={() => selectApp(app)}
              >
                <AppIcon iconUrl={app.icon} appId={app.app_id} name={app.name} />
                <div className="app-tile-name">{app.name || app.app_id}</div>
                <div className="app-tile-summary">{app.summary}</div>
                {/* Verification indicator on tile — subtle, not alarming */}
                {!app.verified && (
                  <div className="tile-unverified-dot" title="Unverified" />
                )}
              </div>
            ))}
          </div>
        </div>

        {/* Detail panel */}
        <div className="detail-panel browse-detail">
          {!activeApp ? (
            <div className="detail-empty">Select an app to view details</div>
          ) : (
            <div className="detail-content">

              <div className="browse-detail-header">
                <AppIcon iconUrl={activeApp.icon} appId={activeApp.app_id} name={activeApp.name} />
                <div>
                  <div className="detail-name">{activeApp.name || activeApp.app_id}</div>
                  <div className="detail-id">{activeApp.app_id}</div>
                  {activeApp.developer_name && (
                    <div className="browse-developer">{activeApp.developer_name}</div>
                  )}
                </div>
              </div>

              {/* Verification — prominent in detail, user must see before installing */}
              <div className="browse-verification">
                <VerifiedBadge
                  verified={activeApp.verified}
                  method={activeApp.verification_method}
                />
                {!activeApp.verified && (
                  <div className="unverified-warning">
                    This app has not been verified by its developer on Flathub.
                    Install only if you trust the source.
                  </div>
                )}
                {activeApp.verified && activeApp.verification_site && (
                  <div className="verified-site">via {activeApp.verification_site}</div>
                )}
              </div>

              {detailLoading && <div className="state-msg">Loading details…</div>}

              {activeApp.description && (
                <SafeDescription html={activeApp.description} />
              )}

              {activeApp.screenshots?.length > 0 && (
                <div className="browse-screenshots">
                  {activeApp.screenshots.slice(0, 3).map((url, i) =>
                    url ? <img key={i} src={url} alt="Screenshot" className="browse-screenshot" /> : null
                  )}
                </div>
              )}

              <div className="detail-grid">
                {activeApp.version && <>
                  <div className="detail-label">Version</div>
                  <div className="detail-value">{activeApp.version}</div>
                </>}
                {activeApp.categories?.length > 0 && <>
                  <div className="detail-label">Category</div>
                  <div className="detail-value">{activeApp.categories.join(', ')}</div>
                </>}
                {activeApp.homepage && <>
                  <div className="detail-label">Website</div>
                  <div className="detail-value">
                    <a href={activeApp.homepage} target="_blank" rel="noreferrer" className="browse-link">
                      {activeApp.homepage}
                    </a>
                  </div>
                </>}
              </div>

              {/* Branch selector — only shown when more than one branch available */}
              {!branchesLoading && branches.length > 1 && (
                <div className="branch-selector">
                  <div className="branch-selector-label">Branch</div>
                  <div className="branch-options">
                    {branches.map(b => (
                      <button
                        key={b.branch}
                        className={`branch-btn ${selectedBranch === b.branch ? 'active' : ''}`}
                        onClick={() => setSelectedBranch(b.branch)}
                        disabled={!!installing}
                      >
                        <span className="branch-name">{b.branch}</span>
                        {b.download_size > 0 && (
                          <span className="branch-size">{formatSize(b.download_size)}</span>
                        )}
                      </button>
                    ))}
                  </div>
                </div>
              )}

              {/* Install size info for selected branch */}
              {activeBranch && (activeBranch.download_size > 0 || activeBranch.installed_size > 0) && (
                <div className="op-info-block">
                  {activeBranch.download_size > 0 && (
                    <div className="op-info-row op-info-highlight">
                      <span>Download size</span>
                      <span>{formatSize(activeBranch.download_size)}</span>
                    </div>
                  )}
                  {activeBranch.installed_size > 0 && (
                    <div className="op-info-row">
                      <span>Installed size</span>
                      <span>{formatSize(activeBranch.installed_size)}</span>
                    </div>
                  )}
                </div>
              )}

              {installing === selected?.app_id && (
                <div className="op-status-bar op-status-inline">
                  <Spinner />
                  <span>Installing {activeApp.name || activeApp.app_id}…</span>
                </div>
              )}

              {installSuccess && isInstalled && (
                <div className="success-banner op-completion">
                  ✓ {installSuccess} installed successfully.
                </div>
              )}

              <div className="detail-actions">
                {isInstalled ? (
                  <button className="btn btn-secondary" disabled>Installed</button>
                ) : (
                  <button
                    className="btn btn-primary"
                    onClick={handleInstall}
                    disabled={!!installing}
                  >
                    {installing === selected?.app_id
                      ? <><Spinner /> Installing…</>
                      : branches.length > 1
                        ? `Install (${selectedBranch})`
                        : 'Install'
                    }
                  </button>
                )}
              </div>

            </div>
          )}
        </div>
      </div>
    </div>
  );
}
