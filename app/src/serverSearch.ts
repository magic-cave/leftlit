import { serverLabel } from './format.ts';
import type { Server } from './protocol/Server';

/** Whether any text the user may know the server by holds the query: its names, ports, folder or command line. */
export const matchesSearch = ({ title, hostName, server }: { title: string; hostName: string; server: Server }, query: string): boolean => {
  if (!query) return true;
  const haystack = [
    title,
    serverLabel(server),
    server.project?.branch ?? '',
    hostName,
    String(server.pid),
    server.cwd ?? '',
    server.command_line,
    ...server.ports.map(String),
  ]
    .join(' ')
    .toLowerCase();
  return haystack.includes(query.toLowerCase());
};
