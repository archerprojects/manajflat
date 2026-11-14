// ManajFlat — useTheme.js
// Version 1.0.0 — Saturday 14 November 2026
// Reads data-theme attribute set by App.jsx. Reacts to runtime changes.

import { useState, useEffect } from 'react';

export function useTheme() {
  const [theme, setTheme] = useState(
    document.documentElement.getAttribute('data-theme') || 'dark'
  );

  useEffect(() => {
    const observer = new MutationObserver(() => {
      setTheme(document.documentElement.getAttribute('data-theme') || 'dark');
    });
    observer.observe(document.documentElement, {
      attributes: true,
      attributeFilter: ['data-theme'],
    });
    return () => observer.disconnect();
  }, []);

  return theme;
}
