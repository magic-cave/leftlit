// PROTOTYPE: which layout a window draws. `?variant=` picks it; the window name keeps it across the
// fixture's in-page navigation (popover → table → back), which drops the query.
export const VARIANTS = ['asis', 'a', 'b'] as const;
export type Variant = (typeof VARIANTS)[number];

export const VARIANT_NAMES: Record<Variant, string> = {
  asis: '지금',
  a: '바꾼 뒤 A — Host를 이어 붙임',
  b: '바꾼 뒤 B — Host를 탭으로 나눔',
};

const NAME_PREFIX = 'variant-';

const isVariant = (value: string | null): value is Variant => VARIANTS.some((each) => each === value);

export const readVariant = (): Variant => {
  const fromQuery = new URLSearchParams(window.location.search).get('variant');
  if (isVariant(fromQuery)) {
    window.name = `${NAME_PREFIX}${fromQuery}`;
    return fromQuery;
  }
  const fromName = window.name.startsWith(NAME_PREFIX) ? window.name.slice(NAME_PREFIX.length) : null;
  return isVariant(fromName) ? fromName : 'asis';
};

export type Mode = 'system' | 'light' | 'dark';

export const readMode = (): Mode => {
  const mode = new URLSearchParams(window.location.search).get('mode');
  return mode === 'light' || mode === 'dark' ? mode : 'system';
};
