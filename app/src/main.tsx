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

// Constraint: the window labels and the log window's `?host=&preset=` match the windows src-tauri opens.
const readView = (): AppView => {
  switch (getCurrentWindow().label) {
    case 'table':
      return { kind: 'table' };
    case 'settings':
      return { kind: 'settings' };
    case 'log':
      return { kind: 'log', ...readLogTarget() };
    default:
      return { kind: 'popover' };
  }
};

const readLogTarget = (): { hostId: string; presetName: string } => {
  const query = new URLSearchParams(window.location.search);
  const hostId = query.get('host');
  const presetName = query.get('preset');
  if (!hostId || !presetName) throw new Error('The log window URL is missing ?host=<id>&preset=<name>');
  return { hostId, presetName };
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
