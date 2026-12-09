import type { ReactNode } from 'react';
import './shared.css';

/** The head row every window shares: an optional leading control, the title, a quiet fact, then trailing controls. */
export const TitleBar = ({ title, meta, leading, trailing }: { title: string; meta?: ReactNode; leading?: ReactNode; trailing?: ReactNode }) => (
  <header className="ll-titlebar">
    {leading}
    <h1 className="ll-title">{title}</h1>
    {meta && <span className="ll-titlebar-meta">{meta}</span>}
    {trailing && (
      <>
        <span className="ll-spacer" />
        {trailing}
      </>
    )}
  </header>
);
