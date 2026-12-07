import type { MessageKey } from './i18n/en';
import type { PresetDefinition } from './protocol/PresetDefinition';
import type { ProtocolErrorCode } from './protocol/ProtocolErrorCode';

// Constraint: mirrors the Agent's rule for Preset names, which also name its log files.
const NAME_PATTERN = /^[A-Za-z0-9._-]+$/;
const ENV_KEY_PATTERN = /^[A-Za-z_][A-Za-z0-9_]*$/;
const MAX_PORT = 65535;
const MIN_PORT = 1;
const PORT_PATTERN = /^\d+$/;
const PORT_SEPARATOR = /[\s,]+/;

export type FieldMessage = { key: MessageKey; params?: Record<string, string | number> };
export type PresetField = 'name' | 'command' | 'cwd' | 'ports' | 'env';
export type PresetFormErrors = Partial<Record<PresetField, FieldMessage>>;
export type PresetFormValues = Record<PresetField, string>;
type Parsed<T> = { value: T } | { error: FieldMessage };

export const EMPTY_PRESET_FORM: PresetFormValues = { name: '', command: '', cwd: '', ports: '', env: '' };

/** Agent refusals of a save that concern one field; any other refusal shows in the form's banner. */
export const fieldRefusals: Partial<Record<ProtocolErrorCode, { field: PresetField; message: MessageKey }>> = {
  preset_command_empty: { field: 'command', message: 'presetCommandRequired' },
  preset_folder_missing: { field: 'cwd', message: 'presetFolderMissing' },
  preset_name_invalid: { field: 'name', message: 'presetNameInvalid' },
  preset_name_taken: { field: 'name', message: 'presetNameTaken' },
};

export const toFormValues = (definition: PresetDefinition): PresetFormValues => ({
  name: definition.name,
  command: definition.command,
  cwd: definition.cwd,
  ports: definition.ports.join(', '),
  env: Object.entries(definition.env)
    .map(([key, value]) => `${key}=${value}`)
    .join('\n'),
});

/**
 * Catches what is obviously wrong before asking the Agent, which still has the final say
 * (it alone knows whether the folder exists on the Host).
 */
export const validatePresetForm = ({
  values,
  takenNames,
}: {
  values: PresetFormValues;
  takenNames: ReadonlySet<string>;
}): { definition: PresetDefinition } | { errors: PresetFormErrors } => {
  const name = values.name.trim();
  const command = values.command.trim();
  const cwd = values.cwd.trim();
  const ports = parsePorts(values.ports);
  const env = parseEnv(values.env);
  const errors: PresetFormErrors = {
    name: validateName(name, takenNames),
    command: command ? undefined : { key: 'presetCommandRequired' },
    cwd: cwd ? undefined : { key: 'presetFolderRequired' },
    ports: 'error' in ports ? ports.error : undefined,
    env: 'error' in env ? env.error : undefined,
  };
  if ('error' in ports || 'error' in env || Object.values(errors).some(Boolean)) return { errors };
  return { definition: { name, command, cwd, ports: ports.value, env: env.value } };
};

const validateName = (name: string, takenNames: ReadonlySet<string>): FieldMessage | undefined => {
  if (!name) return { key: 'presetNameRequired' };
  if (!NAME_PATTERN.test(name)) return { key: 'presetNameInvalid' };
  if (takenNames.has(name)) return { key: 'presetNameTaken' };
  return undefined;
};

const parsePorts = (text: string): Parsed<number[]> => {
  const words = text.split(PORT_SEPARATOR).filter(Boolean);
  const invalid = words.find((word) => !PORT_PATTERN.test(word) || Number(word) < MIN_PORT || Number(word) > MAX_PORT);
  if (invalid !== undefined) return { error: { key: 'presetPortInvalid', params: { value: invalid } } };
  return { value: [...new Set(words.map(Number))] };
};

const parseEnv = (text: string): Parsed<Record<string, string>> => {
  const lines = text
    .split('\n')
    .map((line) => line.trim())
    .filter(Boolean);
  const pairs = lines.map(splitEnvLine);
  const invalidIndex = pairs.findIndex((pair) => pair === null);
  if (invalidIndex !== -1) return { error: { key: 'presetEnvLineInvalid', params: { line: lines[invalidIndex] ?? '' } } };
  const entries = pairs.filter((pair) => pair !== null);
  const keys = entries.map(([key]) => key);
  const repeated = keys.find((key, index) => keys.indexOf(key) !== index);
  if (repeated !== undefined) return { error: { key: 'presetEnvKeyRepeated', params: { key: repeated } } };
  return { value: Object.fromEntries(entries) };
};

const splitEnvLine = (line: string): [string, string] | null => {
  const separator = line.indexOf('=');
  const key = line.slice(0, separator).trim();
  return separator > 0 && ENV_KEY_PATTERN.test(key) ? [key, line.slice(separator + 1)] : null;
};
