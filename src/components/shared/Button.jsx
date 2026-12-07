// ManajFlat — Button.jsx
// Version 1.0.3 — Tuesday 8 December 2026
// variant: 'primary' | 'secondary' | 'destructive'

export default function Button({ children, onClick, variant = 'secondary', disabled = false }) {
  return (
    <button className={`btn btn-${variant}`} onClick={onClick} disabled={disabled}>
      {children}
    </button>
  );
}
