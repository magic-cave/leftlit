import { InternationalizationProvider } from '@astryxdesign/core';
import koreanComponentMessages from '@astryxdesign/core/locales/ko-KR.generated.js';
import { Theme } from '@astryxdesign/core/theme';
import { neutralTheme } from '@astryxdesign/theme-neutral/built';
import { LocaleProvider, type Locale } from './i18n';
import { Popover } from './Popover';

const componentLocales: Record<Locale, string> = { en: 'en', ko: 'ko-KR' };

export const App = ({ locale }: { locale: Locale }) => (
  <Theme theme={neutralTheme} mode="system">
    <InternationalizationProvider locale={componentLocales[locale]} messages={{ 'ko-KR': koreanComponentMessages }}>
      <LocaleProvider locale={locale}>
        <Popover />
      </LocaleProvider>
    </InternationalizationProvider>
  </Theme>
);
