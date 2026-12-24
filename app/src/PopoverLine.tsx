import { useId, type ReactNode } from 'react';
import { openPort, openPortOnLocalhost } from './agent';
import type { HostEntry } from './host/HostEntry';
import { browserAddress, useScopedHost } from './hostScope';
import { useTranslate } from './i18n';
import { needsTunnel } from './portTunnels.ts';

type LineProps = {
  title: ReactNode;
  isOpen: boolean;
  onToggle: () => void;
  ports: ReactNode;
  memory: string;
  /** Shown under the row whether or not it is opened. */
  notice?: ReactNode;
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
export const Line = ({ title, isOpen, onToggle, ports, memory, notice, opened, isQuiet = false, hoverActions, tail, isGroup = false }: LineProps) => {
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
      {notice}
      {isOpen && (
        <div id={openedId} className={isGroup ? 'll-group-members' : 'll-detail'}>
          {opened}
        </div>
      )}
    </div>
  );
};

// Constraint: a 380px row leaves the name too little room once a second port sits beside it.
export const INLINE_PORT_LIMIT = 1;

/** A failure is part of the Host view, where the row shows it, so here it is only logged. */
export const openOnLocalhost = (host: HostEntry, port: number) =>
  void openPortOnLocalhost(host.id, port).catch((error: unknown) => console.error('Opening the port on localhost failed:', error));

/**
 * Port links that open the server in the browser; `openPorts` dims the expected ports nothing listens on yet.
 * `loopbackPorts` are the ones only their Host can reach, which open on this Mac's localhost instead of the Host's address.
 * Ports past `limit` and `moreCount` collapse into one "+N" count.
 */
export const Ports = ({
  ports,
  loopbackPorts,
  openPorts,
  moreCount = 0,
  limit = INLINE_PORT_LIMIT,
}: {
  ports: number[];
  loopbackPorts: number[];
  openPorts?: number[];
  moreCount?: number;
  limit?: number;
}) => {
  const t = useTranslate();
  const host = useScopedHost();
  const shown = ports.slice(0, limit);
  const hidden = ports.slice(limit);
  const hiddenCount = hidden.length + moreCount;
  return (
    <span className="ll-ports">
      {shown.map((port) => {
        const isTunneled = needsTunnel(host, port, loopbackPorts);
        const label = isTunneled ? t('openThroughTunnel', { port }) : t('openInBrowser', { address: browserAddress(host), port });
        const open = () => {
          if (isTunneled) openOnLocalhost(host, port);
          else void openPort(host.id, port).catch((error: unknown) => console.error('Opening the port failed:', error));
        };
        return (
          <button
            key={port}
            type="button"
            className="ll-port"
            data-closed={openPorts ? !openPorts.includes(port) : false}
            aria-label={label}
            title={label}
            onClick={open}
          >
            :{port}
          </button>
        );
      })}
      {hiddenCount > 0 && (
        <span className="ll-tag" title={hidden.length > 0 ? hidden.map((port) => `:${port}`).join(' ') : undefined}>
          +{hiddenCount}
        </span>
      )}
    </span>
  );
};

export const SmallButton = ({ label, onClick, isDisabled = false }: { label: string; onClick: () => void; isDisabled?: boolean }) => (
  <button type="button" className="ll-btn" onClick={onClick} disabled={isDisabled}>
    <span className="ll-truncate">{label}</span>
  </button>
);

/** Every port as a link, for an opened row whose line had room for only some of them. */
export const AllPorts = ({ ports, loopbackPorts, openPorts }: { ports: number[]; loopbackPorts: number[]; openPorts?: number[] }) =>
  ports.length > INLINE_PORT_LIMIT ? (
    <div className="ll-detail-ports">
      <Ports ports={ports} loopbackPorts={loopbackPorts} openPorts={openPorts} limit={ports.length} />
    </div>
  ) : null;

/** The opened row's body: the command line, one line of facts, then the row's actions as words. */
export const LineDetail = ({
  command,
  facts,
  ports,
  notes,
  actions,
}: {
  command: string;
  facts: string;
  ports?: ReactNode;
  notes?: ReactNode;
  actions: ReactNode;
}) => (
  <>
    <div className="ll-detail-command">{command}</div>
    <div className="ll-detail-facts ll-num">{facts}</div>
    {ports}
    {notes}
    <div className="ll-detail-actions">{actions}</div>
  </>
);
