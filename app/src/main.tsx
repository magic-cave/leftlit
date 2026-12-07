import '@astryxdesign/core/reset.css';
import '@astryxdesign/core/astryx.css';
import '@astryxdesign/theme-neutral/theme.css';
import { StrictMode } from 'react';
import { createRoot } from 'react-dom/client';
import { fetchSystemLocale } from './agent';
import { App } from './App';
import { toLocale } from './i18n';

const readLocale = () =>
  fetchSystemLocale().catch((error: unknown) => {
    console.error('Reading the system locale failed; using the browser language:', error);
    return navigator.language;
  });

const root = document.getElementById('root');
if (!root) throw new Error('index.html is missing #root');

void readLocale().then((languageTag) => {
  createRoot(root).render(
    <StrictMode>
      <App locale={toLocale(languageTag)} />
    </StrictMode>,
  );
});
