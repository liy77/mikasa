/** Resolve the editor's explicit backend selection without invoking a shell. */
export function runtimeInvocation(
  runtime: string,
  program: string,
  mikasaPath: string,
  astraPath: string
): { command: string; args: string[] } {
  switch (runtime) {
    case 'mikasa':
      return { command: mikasaPath, args: ['run', '--backend', 'native', program] };
    case 'rust':
      return { command: mikasaPath, args: ['run', '--backend', 'rust', program] };
    default:
      // Keep the existing Astra debugger default (and legacy launch configs).
      return { command: astraPath, args: ['run', program] };
  }
}
