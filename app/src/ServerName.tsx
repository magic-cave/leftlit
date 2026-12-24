import './shared.css';
import { serverBranch, serverTitle } from './format';
import type { Server } from './protocol/Server';

/** A server's title with its branch beside it in quieter text; when they do not fit, the branch gives way first. */
export const ServerName = ({ server, className, tooltip }: { server: Server; className: string; tooltip?: string }) => {
  const branch = serverBranch(server);
  return (
    <>
      <span className={`${className} ll-truncate`} title={tooltip}>
        {serverTitle(server)}
      </span>
      {branch && (
        <span className="ll-branch ll-truncate" title={tooltip}>
          {branch}
        </span>
      )}
    </>
  );
};
