import { InternationalizationProvider } from '@astryxdesign/core';
import koreanComponentMessages from '@astryxdesign/core/locales/ko-KR.generated.js';
import { LayerProvider } from '@astryxdesign/core/Layer';
import { Theme } from '@astryxdesign/core/theme';
import { neutralTheme } from '@astryxdesign/theme-neutral/built';
import { LocaleProvider, type Locale } from './i18n';
import { LogWindow } from './LogWindow';
import { Popover } from './Popover';
import { SettingsWindow } from './SettingsWindow';
import { TableWindow } from './TableWindow';

const componentLocales: Record<Locale, string> = { en: 'en', ko: 'ko-KR' };

export type AppView = { kind: 'popover' } | { kind: 'table' } | { kind: 'settings' } | { kind: 'log'; hostId: string; presetName: string };

export const App = ({ locale, view }: { locale: Locale; view: AppView }) => (
  <Theme theme={neutralTheme} mode="system">
    <InternationalizationProvider locale={componentLocales[locale]} messages={{ 'ko-KR': koreanComponentMessages }}>
      <LocaleProvider locale={locale}>
        <LayerProvider>
          <AppWindow view={view} />
        </LayerProvider>
      </LocaleProvider>
    </InternationalizationProvider>
  </Theme>
);

const AppWindow = ({ view }: { view: AppView }) => {
  switch (view.kind) {
    case 'popover':
      return <Popover />;
    case 'table':
      return <TableWindow />;
    case 'settings':
      return <SettingsWindow />;
    case 'log':
      return <LogWindow hostId={view.hostId} presetName={view.presetName} />;
  }
};
