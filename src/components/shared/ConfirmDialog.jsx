// ManajFlat — ConfirmDialog.jsx
// Version 1.0.0 — Saturday 14 November 2026
// Required before all destructive actions — uninstall, remove runtimes, etc.

export default function ConfirmDialog({ title, message, onConfirm, onCancel, destructive = false }) {
  return (
    <div className="dialog-overlay">
      <div className="dialog">
        <h2>{title}</h2>
        <p>{message}</p>
        <div className="dialog-actions">
          <button className="btn btn-secondary" onClick={onCancel}>Cancel</button>
          <button className={`btn ${destructive ? 'btn-destructive' : 'btn-primary'}`} onClick={onConfirm}>
            Confirm
          </button>
        </div>
      </div>
    </div>
  );
}
