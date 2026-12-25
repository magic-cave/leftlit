import { Button } from '@astryxdesign/core/Button';
import { Stack } from '@astryxdesign/core/Stack';
import { Text } from '@astryxdesign/core/Text';
import { useEffect, useState } from 'react';
import { readRunCommands } from './agent';
import { useTranslate } from './i18n';
import type { RunCommand } from './protocol/RunCommand';

// Goal: the Agent is asked once the user stops typing the folder, not for every letter.
const FOLDER_SETTLE_MS = 300;
const INITIAL_BUTTON_COUNT = 6;

/** The run commands of the folder's `package.json`; empty while they are read, and when there are none. */
export const useRunCommands = (hostId: string, folder: string): RunCommand[] => {
  const [commands, setCommands] = useState<RunCommand[]>([]);
  const trimmedFolder = folder.trim();

  useEffect(() => {
    setCommands([]);
    if (!trimmedFolder) return;
    let isActive = true;
    const timer = window.setTimeout(() => {
      readRunCommands(hostId, trimmedFolder)
        .then((found) => {
          if (isActive) setCommands(found);
        })
        // The form works without the buttons, so a failure is only logged.
        .catch((error: unknown) => console.error('Reading the run commands failed:', error));
    }, FOLDER_SETTLE_MS);
    return () => {
      isActive = false;
      window.clearTimeout(timer);
    };
  }, [hostId, trimmedFolder]);

  return commands;
};

export const RunCommandButtons = ({ commands, onPick }: { commands: RunCommand[]; onPick: (command: string) => void }) => {
  const t = useTranslate();
  const [isShowingAll, setIsShowingAll] = useState(false);
  const shown = isShowingAll ? commands : commands.slice(0, INITIAL_BUTTON_COUNT);
  const hiddenCount = commands.length - shown.length;
  if (commands.length === 0) return null;
  return (
    <Stack gap={1} role="group" aria-label={t('presetRunCommands')}>
      <Text type="supporting">{t('presetRunCommands')}</Text>
      <Stack direction="horizontal" gap={1} wrap="wrap">
        {shown.map(({ script, command }) => (
          <Button key={script} variant="secondary" size="sm" label={script} tooltip={command} onClick={() => onPick(command)} />
        ))}
        {hiddenCount > 0 && (
          <Button variant="ghost" size="sm" label={t('presetRunCommandsMore', { count: hiddenCount })} onClick={() => setIsShowingAll(true)} />
        )}
      </Stack>
    </Stack>
  );
};
