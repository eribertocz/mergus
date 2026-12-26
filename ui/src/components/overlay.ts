import { css } from 'lit';

/** What is over the page: its ground and how it enters and leaves, from wherever it is. */
export const overlay = css`
  .over {
    border: 0;
    border-radius: var(--radius-panel);
    background: var(--color-surface-raised-2);
    color: var(--color-text);
    box-shadow:
      0 0 0 var(--stroke-1) var(--color-border),
      0 var(--space-8) var(--space-24) color-mix(in srgb, var(--color-scrim) 40%, transparent);
    opacity: 0;
    transform: translateY(var(--space-8));
    transition:
      opacity var(--duration-open) var(--easing-enter),
      transform var(--duration-open) var(--easing-enter),
      display var(--duration-open) allow-discrete,
      overlay var(--duration-open) allow-discrete;
  }
  .over:is([open], :popover-open) {
    opacity: 1;
    transform: none;
  }
  @starting-style {
    .over:is([open], :popover-open) {
      opacity: 0;
      transform: translateY(var(--space-8));
    }
  }
`;
