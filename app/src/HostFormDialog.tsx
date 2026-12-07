import { Banner } from '@astryxdesign/core/Banner';
import { Button } from '@astryxdesign/core/Button';
import { Dialog, DialogHeader } from '@astryxdesign/core/Dialog';
import { Layout, LayoutContent, LayoutFooter } from '@astryxdesign/core/Layout';
import { Stack } from '@astryxdesign/core/Stack';
import { TextInput } from '@astryxdesign/core/TextInput';
import { useToast } from '@astryxdesign/core/Toast';
import { useState } from 'react';
import { addRemoteHost } from './agent';
import { hostChangeReasonMessage, readHostChangeFailure } from './hostChangeFailure';
import { useTranslate } from './i18n';

const DIALOG_WIDTH = 480;

type HostFormValues = { alias: string; name: string; browserAddress: string };
const EMPTY_HOST_FORM: HostFormValues = { alias: '', name: '', browserAddress: '' };

/** Mount it to open it. The app checks the alias, so the form only asks for one. */
export const HostFormDialog = ({ onClose }: { onClose: () => void }) => (
  <Dialog
    isOpen
    onOpenChange={(isOpen) => {
      if (!isOpen) onClose();
    }}
    purpose="form"
    width={DIALOG_WIDTH}
  >
    <HostForm onClose={onClose} />
  </Dialog>
);

const HostForm = ({ onClose }: { onClose: () => void }) => {
  const t = useTranslate();
  const showToast = useToast();
  const [values, setValues] = useState<HostFormValues>(EMPTY_HOST_FORM);
  const [aliasError, setAliasError] = useState<string | null>(null);
  const [failure, setFailure] = useState<string | null>(null);
  const [isSaving, setIsSaving] = useState(false);

  const changeField = (field: keyof HostFormValues) => (value: string) => {
    setValues((current) => ({ ...current, [field]: value }));
    if (field === 'alias') setAliasError(null);
  };

  const save = async () => {
    if (isSaving) return;
    const alias = values.alias.trim();
    if (!alias) {
      setAliasError(t('hostAliasRequired'));
      return;
    }
    setIsSaving(true);
    setFailure(null);
    try {
      await addRemoteHost(alias, values.name, values.browserAddress);
      showToast({ body: t('hostAdded', { name: values.name.trim() || alias }), uniqueID: `host-add-${alias}` });
      onClose();
    } catch (error: unknown) {
      setIsSaving(false);
      const reason = readHostChangeFailure(`Adding Host ${alias}`, error);
      if (reason === 'alias_invalid' || reason === 'alias_taken') setAliasError(hostChangeReasonMessage(t, reason));
      else setFailure(t('hostChangeFailed', { reason: reason ? hostChangeReasonMessage(t, reason) : t('reasonUnavailable') }));
    }
  };

  const submit = () => void save();

  return (
    <Layout
      header={<DialogHeader title={t('hostAddTitle')} onOpenChange={() => onClose()} />}
      content={
        <LayoutContent>
          <Stack gap={4}>
            {failure && <Banner status="error" title={failure} isDismissable onDismiss={() => setFailure(null)} />}
            <TextInput
              label={t('hostFieldAlias')}
              description={t('hostFieldAliasDescription')}
              placeholder={t('hostFieldAliasPlaceholder')}
              value={values.alias}
              onChange={changeField('alias')}
              onEnter={submit}
              status={aliasError ? { type: 'error', message: aliasError } : undefined}
              isRequired
              hasAutoFocus
              hasAutoCorrect={false}
              hasSpellCheck={false}
              autoCapitalize="off"
            />
            <TextInput
              label={t('hostFieldName')}
              description={t('hostFieldNameDescription')}
              placeholder={t('hostFieldNamePlaceholder')}
              value={values.name}
              onChange={changeField('name')}
              onEnter={submit}
              isOptional
            />
            <TextInput
              label={t('hostFieldBrowserAddress')}
              description={t('hostFieldBrowserAddressDescription')}
              placeholder={t('hostFieldBrowserAddressPlaceholder')}
              value={values.browserAddress}
              onChange={changeField('browserAddress')}
              onEnter={submit}
              isOptional
              hasAutoCorrect={false}
              hasSpellCheck={false}
              autoCapitalize="off"
            />
          </Stack>
        </LayoutContent>
      }
      footer={
        <LayoutFooter>
          <Stack direction="horizontal" gap={2} hAlign="end">
            <Button variant="secondary" label={t('cancel')} onClick={onClose} />
            <Button variant="primary" label={t('hostAdd')} isLoading={isSaving} onClick={submit} />
          </Stack>
        </LayoutFooter>
      }
    />
  );
};
