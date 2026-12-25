import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { Stack } from '@astryxdesign/core/Stack';
import { TextArea } from '@astryxdesign/core/TextArea';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { useState } from 'react';
import { savePreset } from './agent';
import type { PresetDraft } from './host/PresetDraft';
import { useTranslate } from './i18n';
import {
  EMPTY_PRESET_FORM,
  fieldRefusals,
  toFormValues,
  validatePresetForm,
  type FieldMessage,
  type PresetField,
  type PresetFormErrors,
  type PresetFormValues,
} from './presetForm';
import type { PresetDefinition } from './protocol/PresetDefinition';
import { logFailure, reasonFor } from './requestFailure';
import { RunCommandButtons, useRunCommands } from './RunCommandButtons';
import { usePresetTakeOver } from './usePresetTakeOver';

const DIALOG_WIDTH = 480;
const ENV_ROWS = 4;
// Goal: enough time to read the offer to replace the running server and press it.
const TAKE_OVER_OFFER_MS = 15_000;

/**
 * Mount it to open it, so each opening starts from `original` (the Preset being edited; `null`
 * adds a new one). A new one starts from `draft` when the popover handed one over.
 */
export const PresetFormDialog = ({
  hostId,
  original,
  draft,
  definedNames,
  onClose,
}: {
  hostId: string;
  original: PresetDefinition | null;
  draft: PresetDraft | null;
  definedNames: string[];
  onClose: () => void;
}) => (
  <Dialog
    isOpen
    onOpenChange={(isOpen) => {
      if (!isOpen) onClose();
    }}
    purpose="form"
    width={DIALOG_WIDTH}
  >
    <PresetForm hostId={hostId} original={original} draft={draft} definedNames={definedNames} onClose={onClose} />
  </Dialog>
);

const PresetForm = ({
  hostId,
  original,
  draft,
  definedNames,
  onClose,
}: {
  hostId: string;
  original: PresetDefinition | null;
  draft: PresetDraft | null;
  definedNames: string[];
  onClose: () => void;
}) => {
  const t = useTranslate();
  const showToast = useToast();
  const [values, setValues] = useState<PresetFormValues>(() => {
    const start = original ?? draft?.definition;
    return start ? toFormValues(start) : EMPTY_PRESET_FORM;
  });
  const [errors, setErrors] = useState<PresetFormErrors>({});
  const [failure, setFailure] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);
  const runCommands = useRunCommands(hostId, values.cwd);
  const takeOver = usePresetTakeOver(hostId);
  const originalName = original?.name ?? null;
  const readCommand = draft?.definition.command ?? '';

  const changeField = (field: PresetField) => (value: string) => {
    setValues((current) => ({ ...current, [field]: value }));
    setErrors((current) => ({ ...current, [field]: undefined }));
  };

  const translateMessage = ({ key, params }: FieldMessage) => t(key, params);

  const statusOf = (field: PresetField) => {
    const message = errors[field];
    return message ? { type: 'error' as const, message: translateMessage(message) } : undefined;
  };

  const describeCommand = () => {
    if (readCommand === '' || values.command !== readCommand) return t('presetFieldCommandDescription');
    return t(runCommands.length > 0 ? 'presetCommandReadPick' : 'presetCommandRead');
  };

  const announceSaved = (name: string) => {
    const leftover = draft?.leftover ?? null;
    showToast({
      body: t('presetSaved', { name }),
      uniqueID: `preset-save-${name}`,
      ...(leftover && {
        autoHideDuration: TAKE_OVER_OFFER_MS,
        endContent: <Button variant="ghost" size="sm" label={t('presetTakeOver')} clickAction={() => takeOver(name, leftover)} />,
      }),
    });
  };

  const save = async () => {
    if (isSaving) return;
    const takenNames = new Set(definedNames.filter((name) => name !== originalName));
    const result = validatePresetForm({ values, takenNames });
    if ('errors' in result) {
      setErrors(result.errors);
      return;
    }
    const { name } = result.definition;
    setIsSaving(true);
    setFailure(null);
    try {
      await savePreset(hostId, originalName, result.definition);
      announceSaved(name);
      onClose();
    } catch (error: unknown) {
      setIsSaving(false);
      const { code } = logFailure(`Saving Preset ${name}`, error);
      const refusal = code ? fieldRefusals[code] : undefined;
      if (refusal) setErrors((current) => ({ ...current, [refusal.field]: { key: refusal.message } }));
      else setFailure(t('presetSaveFailed', { reason: reasonFor(t, code) }));
    }
  };

  const submit = () => void save();

  return (
    <Layout
      header={
        <DialogHeader
          title={original ? t('presetEditTitle', { name: original.name }) : t('presetAdd')}
          onOpenChange={() => onClose()}
        />
      }
      content={
        <LayoutContent>
          <Stack gap={4}>
            {failure && <Banner status="error" title={failure} isDismissable onDismiss={() => setFailure(null)} />}
            <TextInput
              label={t('presetFieldName')}
              description={t('presetFieldNameDescription')}
              placeholder={t('presetFieldNamePlaceholder')}
              value={values.name}
              onChange={changeField('name')}
              onEnter={submit}
              status={statusOf('name')}
              isRequired
              hasAutoFocus
              hasAutoCorrect={false}
              hasSpellCheck={false}
              autoCapitalize="off"
            />
            <TextInput
              label={t('presetFieldCommand')}
              description={describeCommand()}
              placeholder={t('presetFieldCommandPlaceholder')}
              value={values.command}
              onChange={changeField('command')}
              onEnter={submit}
              status={statusOf('command')}
              isRequired
              hasAutoCorrect={false}
              hasSpellCheck={false}
              autoCapitalize="off"
            />
            <RunCommandButtons commands={runCommands} onPick={changeField('command')} />
            <TextInput
              label={t('presetFieldFolder')}
              description={t('presetFieldFolderDescription')}
              placeholder={t('presetFieldFolderPlaceholder')}
              value={values.cwd}
              onChange={changeField('cwd')}
              onEnter={submit}
              status={statusOf('cwd')}
              isRequired
              hasAutoCorrect={false}
              hasSpellCheck={false}
              autoCapitalize="off"
            />
            <TextInput
              label={t('presetFieldPorts')}
              description={t('presetFieldPortsDescription')}
              placeholder={t('presetFieldPortsPlaceholder')}
              value={values.ports}
              onChange={changeField('ports')}
              onEnter={submit}
              status={statusOf('ports')}
              inputMode="numeric"
              isOptional
            />
            <TextArea
              label={t('presetFieldEnv')}
              description={t('presetFieldEnvDescription')}
              placeholder={t('presetFieldEnvPlaceholder')}
              value={values.env}
              onChange={changeField('env')}
              status={statusOf('env')}
              rows={ENV_ROWS}
              hasSpellCheck={false}
              hasAutoCorrect={false}
              autoCapitalize="off"
              isOptional
            />
          </Stack>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <Stack direction="horizontal" gap={2} hAlign="end">
            <Button variant="secondary" label={t('cancel')} onClick={onClose} />
            <Button variant="primary" label={t('save')} isLoading={isSaving} onClick={submit} />
          </Stack>
        </LayoutFooter>
      }
    />
  );
};
