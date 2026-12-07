import { createContext, useContext, type ReactNode } from 'react';
import { en, type MessageKey, type Messages } from './en';
import { ko } from './ko';

export type Locale = 'en' | 'ko';

const catalogs: Record<Locale, Messages> = { en, ko };

export const toLocale = (languageTag: string): Locale => (languageTag.toLowerCase().startsWith('ko') ? 'ko' : 'en');

export const formatMessage = (locale: Locale, key: MessageKey, params: Record<string, string> = {}): string =>
  catalogs[locale][key].replace(/\{(\w+)\}/g, (placeholder, name: string) => params[name] ?? placeholder);

const LocaleContext = createContext<Locale>('en');

export const LocaleProvider = ({ locale, children }: { locale: Locale; children: ReactNode }) => (
  <LocaleContext.Provider value={locale}>{children}</LocaleContext.Provider>
);

export const useTranslate = () => {
  const locale = useContext(LocaleContext);
  return (key: MessageKey, params?: Record<string, string>) => formatMessage(locale, key, params);
};
