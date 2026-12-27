export interface InstallerConfig {
  origins: string[];
  authOrigins: string[];
  testpage: boolean;
  setupName: string;
}
export function readInstallerConfig(raw: unknown): InstallerConfig;
export function rustConfig(config: InstallerConfig): InstallerConfig;
export function setupCommand(
  config: InstallerConfig,
  options: { version: string; exe: string; outDir: string; iscc?: string; script?: string },
): { command: string; args: string[]; setup: string };
