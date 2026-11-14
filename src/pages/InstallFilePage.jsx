// ManajFlat — pages/InstallFilePage.jsx
// Version 1.0.0 — Saturday 14 November 2026
// Install a local .flatpak bundle. Once a file is chosen (picker, Open With or
// double-click), the bundle's required runtime is read and shown before anything
// is installed. A missing runtime can be installed from Flathub only — the backend
// checks that the system flathub remote is enabled and signed by Flathub's key.
// An end-of-life runtime gets flatpak's own end-of-life warning before a
// first install, with newer runtime branches and any Flathub build of the app.

import { useState, useEffect } from 'react';
import { invoke } from '@tauri-apps/api/core';
import { open } from '@tauri-apps/plugin-dialog';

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

export default function InstallFilePage({ pendingBundle, onBundleConsumed }) {
  const [path, setPath]                   = useState(null);
  const [info, setInfo]                   = useState(null);   // BundleInfo from inspect_bundle
  const [checking, setChecking]           = useState(false);
  const [runtimeInstalling, setRuntimeInstalling] = useState(false);
  const [appInstalling, setAppInstalling] = useState(false);
  const [error, setError]                 = useState(null);
  const [success, setSuccess]             = useState(null);
  const [advice, setAdvice]               = useState(null);   // RuntimeAdvice
  const [adviceLoading, setAdviceLoading] = useState(false);

  const busy = checking || runtimeInstalling || appInstalling;

  const inspect = async (p) => {
    setChecking(true);
    setError(null);
    try {
      const bi = await invoke('inspect_bundle', { path: p });
      setInfo(bi);
      loadAdvice(bi);
    } catch (e) {
      setInfo(null);
      setError(extractError(e));
    } finally {
      setChecking(false);
    }
  };

  // End-of-life advice reads Flathub metadata, so it follows the card.
  const loadAdvice = async (bi) => {
    const rt = bi?.runtime;
    if (!rt) { setAdvice(null); return; }
    setAdviceLoading(true);
    try {
      setAdvice(await invoke('runtime_advice', {
        appId: bi.app_id, id: rt.id, arch: rt.arch, branch: rt.branch,
      }));
    } catch {
      setAdvice({ checked: false });
    } finally {
      setAdviceLoading(false);
    }
  };

  const selectFile = async (p) => {
    setPath(p);
    setInfo(null);
    setAdvice(null);
    setSuccess(null);
    await inspect(p);
  };

  const chooseFile = async () => {
    try {
      const p = await open({
        title: 'Select Flatpak Bundle',
        filters: [
          { name: 'Flatpak Bundle', extensions: ['flatpak'] },
          { name: 'All Files', extensions: ['*'] },
        ],
      });
      if (typeof p === 'string' && p) await selectFile(p);
    } catch (e) {
      setError(extractError(e));
    }
  };

  // Open With / double-click — fill in the file and run the runtime check.
  // Nothing is installed until Install app is pressed.
  useEffect(() => {
    if (!pendingBundle) return;
    onBundleConsumed?.();
    selectFile(pendingBundle);
  }, [pendingBundle]);

  const installRuntime = async () => {
    const r = info?.runtime;
    if (!r) return;
    setRuntimeInstalling(true);
    setError(null);
    try {
      await invoke('install_runtime', { id: r.id, arch: r.arch, branch: r.branch });
      setSuccess(`Runtime ${r.id} ${r.branch} installed from Flathub.`);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setRuntimeInstalling(false);
      await inspect(path);  // re-check installed state
    }
  };

  const installApp = async () => {
    setAppInstalling(true);
    setError(null);
    setSuccess(null);
    try {
      await invoke('install_from_file', { path });
      setSuccess(`Installed ${info?.app_id || path.split('/').pop()}.`);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setAppInstalling(false);
    }
  };

  const openFlathub = () => {
    if (!info?.runtime) return;
    invoke('open_flathub_page', { id: info.runtime.id }).catch(e => setError(extractError(e)));
  };

  const openAppOnFlathub = () => {
    invoke('open_flathub_page', { id: info.app_id }).catch(e => setError(extractError(e)));
  };

  // Installs the Flathub build instead of the bundle — Browse Flathub's install.
  const installFromFlathub = async () => {
    setAppInstalling(true);
    setError(null);
    setSuccess(null);
    try {
      await invoke('install_app', { appId: info.app_id, branch: 'stable' });
      setSuccess(`Installed ${info.app_id} from Flathub.`);
    } catch (e) {
      setError(extractError(e));
    } finally {
      setAppInstalling(false);
    }
  };

  const r = info?.runtime;
  const src = info?.source;
  const trusted = src?.state === 'trusted';
  const runtimeReady = !r || info?.runtime_installed;

  return (
    <div className="installfile-page">
      <div className="page-header">
        <h1>Install from File</h1>
      </div>

      {success && <div className="success-banner">{success}</div>}
      {error   && <div className="error-banner">{error}</div>}

      <div className="installfile-picker">
        <input
          type="text"
          className="search-input installfile-path"
          readOnly
          placeholder="No file chosen — select a .flatpak bundle"
          value={path || ''}
        />
        <button className="btn btn-secondary" onClick={chooseFile} disabled={busy}>
          Choose File…
        </button>
      </div>

      {checking && <div className="state-msg"><Spinner /> Reading bundle…</div>}

      {info && !checking && (
        <div className="runtime-card">
          <div className="runtime-card-app">
            Bundle: <code>{info.app_id || path.split('/').pop()}</code>
          </div>

          {r ? (
            <>
              <div className="runtime-card-title">
                Requires runtime <strong>{r.id}</strong> {r.branch} ({r.arch})
                <span className={`runtime-badge ${info.runtime_installed ? 'ok' : 'missing'}`}>
                  {info.runtime_installed ? 'Installed' : 'Not installed'}
                </span>
              </div>

              {!info.runtime_installed && (
                <>
                  <div className="runtime-ref">
                    Source: <code>runtime/{r.id}/{r.arch}/{r.branch}</code> from Flathub
                  </div>
                  <div className={`runtime-source ${trusted ? 'ok' : 'warn'}`}>
                    {src?.message}
                  </div>
                </>
              )}

              {adviceLoading && (
                <div className="state-msg"><Spinner /> Checking end-of-life status…</div>
              )}
              {!adviceLoading && advice && !advice.checked && (
                <div className="runtime-hint">
                  End-of-life status unknown — no flathub remote could be read.
                </div>
              )}
              {!adviceLoading && advice?.eol && (
                <div className="runtime-eol">
                  <div className="runtime-eol-head">
                    End-of-life runtime — it no longer gets security updates.
                  </div>
                  <pre className="runtime-eol-text">{advice.warning.join('\n')}</pre>
                  {(advice.newest_in_series || advice.newest) && (
                    <div className="runtime-eol-line">
                      Newer runtime:{' '}
                      {advice.newest_in_series && (
                        <><code>{r.id} {advice.newest_in_series}</code> is the current version of this series</>
                      )}
                      {advice.newest_in_series && advice.newest && advice.newest !== advice.newest_in_series && '; '}
                      {advice.newest && advice.newest !== advice.newest_in_series && (
                        <><code>{r.id} {advice.newest}</code> is the newest</>
                      )}
                      . An app runs only on the runtime it was built for, so a newer
                      runtime needs a newer build of the app.
                    </div>
                  )}
                  {advice.flathub_app ? (
                    <div className="runtime-eol-line">
                      A Flathub build of this app uses{' '}
                      <code>
                        {advice.flathub_app.runtime
                          ? `${advice.flathub_app.runtime.id} ${advice.flathub_app.runtime.branch}`
                          : 'an unknown runtime'}
                      </code>
                      {advice.flathub_app.runtime_eol ? ' — also end-of-life.' : '.'}
                      <div className="runtime-actions">
                        <button className="btn btn-secondary" onClick={openAppOnFlathub}>
                          View app on Flathub
                        </button>
                        <button
                          className="btn btn-primary"
                          onClick={installFromFlathub}
                          disabled={!trusted || busy}
                        >
                          Install from Flathub instead
                        </button>
                      </div>
                    </div>
                  ) : advice.app_on_flathub_checked && (
                    <div className="runtime-eol-line">
                      This app is not on Flathub. Ask its developer for a build that uses a
                      current runtime.
                    </div>
                  )}
                </div>
              )}

              <div className="runtime-actions">
                <button className="btn btn-secondary" onClick={openFlathub}>
                  View on Flathub
                </button>
                {!info.runtime_installed && (
                  <button
                    className="btn btn-primary"
                    onClick={installRuntime}
                    disabled={!trusted || busy}
                  >
                    {runtimeInstalling ? <><Spinner /> Installing runtime…</> : 'Install runtime'}
                  </button>
                )}
              </div>
            </>
          ) : (
            <div className="runtime-card-title">
              The bundle does not name a runtime. Install it and flatpak will report any problem.
            </div>
          )}

          <div className="runtime-actions installfile-install">
            <button
              className="btn btn-primary"
              onClick={installApp}
              disabled={!runtimeReady || busy}
            >
              {appInstalling ? <><Spinner /> Installing…</> : 'Install app'}
            </button>
            {!runtimeReady && (
              <span className="runtime-hint">Install the runtime first.</span>
            )}
          </div>
        </div>
      )}
    </div>
  );
}
