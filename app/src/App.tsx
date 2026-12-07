import { InternationalizationProvider } from '@astryxdesign/core';
import koreanComponentMessages from '@astryxdesign/core/locales/ko-KR.generated.js';
import { LayerProvider } from '@astryxdesign/core/Layer';
import { Theme } from '@astryxdesign/core/theme';
import { neutralTheme } from '@astryxdesign/theme-neutral/built';
import { LocaleProvider, type Locale } from './i18n';
import { Popover } from './Popover';
import { TableWindow } from './TableWindow';

const componentLocales: Record<Locale, string> = { en: 'en', ko: 'ko-KR' };

export type AppView = 'popover' | 'table';

export const App = ({ locale, view }: { locale: Locale; view: AppView }) => (
  <Theme theme={neutralTheme} mode="system">
    <InternationalizationProvider locale={componentLocales[locale]} messages={{ 'ko-KR': koreanComponentMessages }}>
      <LocaleProvider locale={locale}>
        <LayerProvider>
          {view === 'table' ? <TableWindow /> : <Popover />}
        </LayerProvider>
      </LocaleProvider>
    </InternationalizationProvider>
  </Theme>
);
