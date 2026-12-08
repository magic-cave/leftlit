import { InternationalizationProvider } from '@astryxdesign/core';
import koreanComponentMessages from '@astryxdesign/core/locales/ko-KR.generated.js';
import { LayerProvider } from '@astryxdesign/core/Layer';
import { Theme } from '@astryxdesign/core/theme';
import { neutralTheme } from '@astryxdesign/theme-neutral/built';
import { LocaleProvider, type Locale } from './i18n';
import { LogWindow } from './LogWindow';
import { Popover } from './Popover';
import { PopoverNext } from './prototype/PopoverNext';
import { SettingsNext } from './prototype/SettingsNext';
import { TableNext } from './prototype/TableNext';
import type { Mode, Variant } from './prototype/variant';
import { SettingsWindow } from './SettingsWindow';
import { TableWindow } from './TableWindow';

const componentLocales: Record<Locale, string> = { en: 'en', ko: 'ko-KR' };

export type AppView = { kind: 'popover' } | { kind: 'table' } | { kind: 'settings' } | { kind: 'log'; hostId: string; presetName: string };

export const App = ({ locale, view, variant, mode }: { locale: Locale; view: AppView; variant: Variant; mode: Mode }) => (
  <Theme theme={neutralTheme} mode={mode}>
    <InternationalizationProvider locale={componentLocales[locale]} messages={{ 'ko-KR': koreanComponentMessages }}>
      <LocaleProvider locale={locale}>
        <LayerProvider>
          <AppWindow view={view} variant={variant} />
        </LayerProvider>
      </LocaleProvider>
    </InternationalizationProvider>
  </Theme>
);

const AppWindow = ({ view, variant }: { view: AppView; variant: Variant }) => {
  switch (view.kind) {
    case 'popover':
      return variant === 'asis' ? <Popover /> : <PopoverNext variant={variant} />;
    case 'table':
      return variant === 'asis' ? <TableWindow /> : <TableNext />;
    case 'settings':
      return variant === 'asis' ? <SettingsWindow /> : <SettingsNext />;
    case 'log':
      return <LogWindow hostId={view.hostId} presetName={view.presetName} />;
  }
};
