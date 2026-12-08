// PROTOTYPE: glyphs Astryx has no built-in meaning for. The real build picks an icon package.
import type { SVGProps } from 'react';

const stroke = (path: string) => (props: SVGProps<SVGSVGElement>) => (
  <svg viewBox="0 0 24 24" fill="none" stroke="currentColor" strokeWidth={1.75} strokeLinecap="round" strokeLinejoin="round" aria-hidden {...props}>
    <path d={path} />
  </svg>
);

export const LogIcon = stroke('M5 4h14v16H5z M8.5 9h7 M8.5 12.5h7 M8.5 16h4');
export const RestartIcon = stroke('M20 12a8 8 0 1 1-2.6-5.9 M20 4v4.5h-4.5');
export const ExpandIcon = stroke('M14 4h6v6 M20 4l-7 7 M10 20H4v-6 M4 20l7-7');
export const GearIcon = stroke(
  'M12 9a3 3 0 1 0 0 6 3 3 0 0 0 0-6z M19 12a7 7 0 0 0-.1-1.2l2-1.5-2-3.4-2.3.9a7 7 0 0 0-2.1-1.2L14 3h-4l-.5 2.6a7 7 0 0 0-2.1 1.2l-2.3-.9-2 3.4 2 1.5a7 7 0 0 0 0 2.4l-2 1.5 2 3.4 2.3-.9a7 7 0 0 0 2.1 1.2L10 21h4l.5-2.6a7 7 0 0 0 2.1-1.2l2.3.9 2-3.4-2-1.5c.1-.4.1-.8.1-1.2z',
);
export const BackIcon = stroke('M10 6l-6 6 6 6 M4 12h16');
export const TrashIcon = stroke('M4 7h16 M9 7V4h6v3 M6 7l1 13h10l1-13 M10 11v5 M14 11v5');
export const PencilIcon = stroke('M4 20l1-4L16 5l3 3L8 19z M14 7l3 3');
export const PlusIcon = stroke('M12 5v14 M5 12h14');
