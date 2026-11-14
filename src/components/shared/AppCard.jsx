// ManajFlat — AppCard.jsx
// Version 1.0.0 — Saturday 14 November 2026
// Reusable card for installed list and browse grid.

export default function AppCard({ app, onClick }) {
  return (
    <div className="app-card" onClick={onClick}>
      {app.icon && <img src={app.icon} alt={app.name} className="app-card-icon" />}
      <div className="app-card-info">
        <div className="app-card-name">{app.name}</div>
        <div className="app-card-summary">{app.summary}</div>
      </div>
    </div>
  );
}
