import '@astryxdesign/core/reset.css';
import '@astryxdesign/core/astryx.css';
import '@astryxdesign/theme-neutral/theme.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { fetchSystemLocale } from './agent';
import { getCurrentWindow } from '@tauri-apps/api/window';
import { App, type AppView } from './App';
import { toLocale } from './i18n';

const readLocale = () =>
  fetchSystemLocale().catch((error: unknown) => {
    console.error('Reading the system locale failed; using the browser language:', error);
    return navigator.language;
  });

// Constraint: the window labels and the log window's `?preset=` match the windows src-tauri opens.
const readView = (): AppView => {
  switch (getCurrentWindow().label) {
    case 'table':
      return { kind: 'table' };
    case 'settings':
      return { kind: 'settings' };
    case 'log':
      return { kind: 'log', presetName: readLogPresetName() };
    default:
      return { kind: 'popover' };
  }
};

const readLogPresetName = (): string => {
  const presetName = new URLSearchParams(window.location.search).get('preset');
  if (!presetName) throw new Error('The log window URL is missing ?preset=<name>');
  return presetName;
};

const view = readView();

const root = document.getElementById('root');
if (!root) throw new Error('index.html is missing #root');

void readLocale().then((languageTag) => {
  createRoot(root).render(
    <StrictMode>
      <App locale={toLocale(languageTag)} view={view} />
    </StrictMode>,
  );
});
