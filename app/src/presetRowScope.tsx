import { createContext, useContext, useEffect, useState, type ReactNode } from 'react';
import type { HostEntry } from './host/HostEntry';
import { useScopedHost } from './hostScope';
import { beginStart, finishStart, isFailureShown, observePresets, type PresetRow, type PresetRows } from './presetRows.ts';

type ChangeRow = (hostId: string, name: string, change: (row: PresetRow) => PresetRow) => void;

const PresetRowsContext = createContext<{ rows: PresetRows; changeRow: ChangeRow } | null>(null);

/** Watches the Presets of every Host, so one that fails behind another tab is open when the user comes back to it. */
export const PresetRowsScope = ({ hosts, children }: { hosts: HostEntry[]; children: ReactNode }) => {
  const [rows, setRows] = useState<PresetRows>({});
  useEffect(() => setRows((current) => observePresets(current, hosts)), [hosts]);

  const changeRow: ChangeRow = (hostId, name, change) =>
    setRows((current) => {
      const row = current[hostId]?.[name];
      return row ? { ...current, [hostId]: { ...current[hostId], [name]: change(row) } } : current;
    });

  return <PresetRowsContext.Provider value={{ rows, changeRow }}>{children}</PresetRowsContext.Provider>;
};

export const usePresetRow = (name: string) => {
  const context = useContext(PresetRowsContext);
  if (context === null) throw new Error('usePresetRow needs a PresetRowsScope above it');
  const host = useScopedHost();
  const row = context.rows[host.id]?.[name];
  const changeRow = (change: (row: PresetRow) => PresetRow) => context.changeRow(host.id, name, change);
  return {
    isOpen: row?.isOpen ?? false,
    isFailureShown: row !== undefined && isFailureShown(row),
    startCount: row?.startCount ?? 0,
    open: () => changeRow((current) => ({ ...current, isOpen: true })),
    toggle: () => changeRow((current) => ({ ...current, isOpen: !current.isOpen })),
    beginStart: () => changeRow(beginStart),
    finishStart: (isStarted: boolean) => changeRow((current) => finishStart(current, isStarted)),
  };
};
