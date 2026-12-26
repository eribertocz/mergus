/** The manifest of the pieces (MG-REQ-1440), as the build writes it. */
import type { Method } from '../messages/messages';

export interface Told {
  readonly language: string;
  readonly text: string;
}

export interface BackendPath {
  readonly template: string;
  readonly methods: readonly Method[];
  readonly query?: readonly string[];
  readonly stream?: boolean;
}

export interface Piece {
  readonly id: string;
  readonly kind: 'section' | 'side_panel' | 'command';
  readonly title: readonly Told[];
  readonly icon?: string;
  readonly document: string;
  readonly files: readonly {
    readonly path: string;
    readonly sha256: string;
    readonly type: string;
  }[];
  readonly permission: string;
  readonly routes?: readonly string[];
  readonly budgets: { readonly bytes: number; readonly first_draw_ms: number };
}

export interface ReferenceRoute {
  readonly kind: string;
  readonly piece: string;
  readonly route: string;
}

export interface Manifest {
  readonly contract: 'ceyx.ui_manifest';
  readonly contract_version: string;
  readonly module: string;
  readonly version: string;
  readonly host: number;
  readonly backend: { readonly base: string; readonly paths: readonly BackendPath[] };
  readonly permissions: readonly {
    readonly name: string;
    readonly title: readonly Told[];
    readonly description: readonly Told[];
  }[];
  readonly pieces: readonly Piece[];
  readonly references?: readonly ReferenceRoute[];
  readonly search?: { readonly path: string; readonly kinds: readonly string[] };
  readonly languages: readonly string[];
}

/** The text of `told` in `language`, or the first it has. */
export const inLanguage = (told: readonly Told[], language: string): string =>
  (told.find((one) => one.language === language) ?? told[0])?.text ?? '';

/** An action of a section that the search finds: its route opens its confirmation. */
export interface Action {
  readonly title: readonly Told[];
  readonly piece: string;
  readonly route: string;
  readonly permission: string;
}
