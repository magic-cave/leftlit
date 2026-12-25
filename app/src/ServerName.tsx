import './shared.css';
import { serverBranch, serverShortTitle } from './format';
import type { Server } from './protocol/Server';

/** A server's short title with its branch beside it in quieter text; when they do not fit, the branch gives way first but keeps enough to be told apart. */
export const ServerName = ({ server, className, tooltip }: { server: Server; className: string; tooltip?: string }) => {
  const branch = serverBranch(server);
  return (
    <>
      <span className={`${className} ll-truncate`} title={tooltip}>
        {serverShortTitle(server)}
      </span>
      {branch && (
        <span className="ll-branch ll-truncate" title={tooltip}>
          {branch}
        </span>
      )}
    </>
  );
};
