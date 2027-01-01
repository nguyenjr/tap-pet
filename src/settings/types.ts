import type { SettingsPatch } from "../types/ipc.generated";

export type PartialSettingsPatch = {
  [K in keyof SettingsPatch]?: Partial<NonNullable<SettingsPatch[K]>> | null;
};

export type PatchSettingsFn = (patch: PartialSettingsPatch) => Promise<void>;

export function xpForNextLevel(level: number): number {
  return Math.floor(50 * Math.pow(Math.max(1, level), 1.5));
}
