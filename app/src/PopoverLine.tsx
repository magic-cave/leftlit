import { useId, type ReactNode } from 'react';
import { openPort } from './agent';
import { browserAddress, useScopedHost } from './hostScope';
import { useTranslate } from './i18n';

type LineProps = {
  title: ReactNode;
  isOpen: boolean;
  onToggle: () => void;
  ports: ReactNode;
  memory: string;
  /** What opening the row shows: the details of one server, or the members of a Duplicate group. */
  opened: ReactNode;
  isQuiet?: boolean;
  /** Shown only while the row is pointed at, focused or opened. */
  hoverActions?: ReactNode;
  tail?: ReactNode;
  isGroup?: boolean;
};

/**
 * One server on one line: name, ports, memory and a fixed end column, aligned across every row.
 * Clicking the name opens what lies below it.
 */
export const Line = ({ title, isOpen, onToggle, ports, memory, opened, isQuiet = false, hoverActions, tail, isGroup = false }: LineProps) => {
  const openedId = useId();
  return (
    <div className="ll-item" data-open={isOpen} data-group={isGroup}>
      <div className="ll-row" data-quiet={isQuiet}>
        <button type="button" className="ll-row-main" aria-expanded={isOpen} aria-controls={isOpen ? openedId : undefined} onClick={onToggle}>
          {title}
        </button>
        <span className="ll-row-actions">{hoverActions}</span>
        {ports}
        <span className="ll-mem ll-num">{memory}</span>
        <span className="ll-row-tail">{tail}</span>
      </div>
      {isOpen && (
        <div id={openedId} className={isGroup ? 'll-group-members' : 'll-detail'}>
          {opened}
        </div>
      )}
    </div>
  );
};

/** Port links that open the server in the browser; `openPorts` dims the expected ports nothing listens on yet. */
export const Ports = ({ ports, openPorts, moreCount = 0 }: { ports: number[]; openPorts?: number[]; moreCount?: number }) => {
  const t = useTranslate();
  const host = useScopedHost();
  return (
    <span className="ll-ports">
      {ports.map((port) => {
        const label = t('openInBrowser', { address: browserAddress(host), port });
        return (
          <button
            key={port}
            type="button"
            className="ll-port"
            data-closed={openPorts ? !openPorts.includes(port) : false}
            aria-label={label}
            title={label}
            onClick={() => void openPort(host.id, port).catch((error: unknown) => console.error('Opening the port failed:', error))}
          >
            :{port}
          </button>
        );
      })}
      {moreCount > 0 && <span className="ll-tag">+{moreCount}</span>}
    </span>
  );
};

export const SmallButton = ({ label, onClick }: { label: string; onClick: () => void }) => (
  <button type="button" className="ll-btn" onClick={onClick}>
    {label}
  </button>
);

/** The opened row's body: the command line, one line of facts, then the row's actions as words. */
export const LineDetail = ({ command, facts, notes, actions }: { command: string; facts: string; notes?: ReactNode; actions: ReactNode }) => (
  <>
    <div className="ll-detail-command">{command}</div>
    <div className="ll-detail-facts ll-num">{facts}</div>
    {notes}
    <div className="ll-detail-actions">{actions}</div>
  </>
);
