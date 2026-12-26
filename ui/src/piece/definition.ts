/**
 * What a section says of itself, in the file `piece.ts` of its folder. The build writes the
 * manifest from it (MG-REQ-1440), so it holds only values.
 */
import type { IconName } from '../components/icons';
import type { BackendPath, Piece } from '../frame/manifest';
import type { Kind } from '../messages/reference';

export interface Definition {
  /** The name of the folder. */
  readonly id: string;
  readonly kind: Exclude<Piece['kind'], 'command'>;
  /** The key of its name, in a message file of `locales/`. */
  readonly title: string;
  /** Of a section, and only of it. */
  readonly icon?: IconName;
  /** The paths it answers, such as `/{run}`; of a section, and only of it. */
  readonly routes?: readonly string[];
  /** What it asks of the API, without its events when it has none. */
  readonly asks: readonly BackendPath[];
  /** The objects of Mergus it shows, and the path of each, with `{id}`. */
  readonly references?: Readonly<Partial<Record<Kind, string>>>;
  /** What the search finds to do in it; the route opens a confirmation. */
  readonly actions?: readonly {
    readonly title: string;
    readonly route: string;
    readonly permission: 'operate' | 'change' | 'promote';
  }[];
}
