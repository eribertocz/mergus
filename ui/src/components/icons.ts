/** The icons of Lucide the UI draws, copied into the build as SVG text. */
import arrowDown from 'lucide-static/icons/arrow-down.svg?raw';
import arrowUp from 'lucide-static/icons/arrow-up.svg?raw';
import check from 'lucide-static/icons/check.svg?raw';
import chevronDown from 'lucide-static/icons/chevron-down.svg?raw';
import chevronRight from 'lucide-static/icons/chevron-right.svg?raw';
import circleCheck from 'lucide-static/icons/circle-check.svg?raw';
import circleHelp from 'lucide-static/icons/circle-help.svg?raw';
import circleX from 'lucide-static/icons/circle-x.svg?raw';
import clock from 'lucide-static/icons/clock.svg?raw';
import copy from 'lucide-static/icons/copy.svg?raw';
import ellipsis from 'lucide-static/icons/ellipsis.svg?raw';
import heartPulse from 'lucide-static/icons/heart-pulse.svg?raw';
import fileUp from 'lucide-static/icons/file-up.svg?raw';
import globe from 'lucide-static/icons/globe.svg?raw';
import info from 'lucide-static/icons/info.svg?raw';
import inbox from 'lucide-static/icons/inbox.svg?raw';
import layers from 'lucide-static/icons/layers.svg?raw';
import loaderCircle from 'lucide-static/icons/loader-circle.svg?raw';
import workflow from 'lucide-static/icons/workflow.svg?raw';
import chartGantt from 'lucide-static/icons/chart-gantt.svg?raw';
import pause from 'lucide-static/icons/pause.svg?raw';
import play from 'lucide-static/icons/play.svg?raw';
import plus from 'lucide-static/icons/plus.svg?raw';
import refreshCw from 'lucide-static/icons/refresh-cw.svg?raw';
import search from 'lucide-static/icons/search.svg?raw';
import settings from 'lucide-static/icons/settings.svg?raw';
import table2 from 'lucide-static/icons/table-2.svg?raw';
import triangleAlert from 'lucide-static/icons/triangle-alert.svg?raw';
import triangleExclamationPoint from 'lucide-static/icons/triangle-exclamation-point.svg?raw';
import undo2 from 'lucide-static/icons/undo-2.svg?raw';
import x from 'lucide-static/icons/x.svg?raw';
import plug from 'lucide-static/icons/plug.svg?raw';
import boxes from 'lucide-static/icons/boxes.svg?raw';
import arrowRight from 'lucide-static/icons/arrow-right.svg?raw';
import columns3 from 'lucide-static/icons/columns-3.svg?raw';
import sunMoon from 'lucide-static/icons/sun-moon.svg?raw';
import zap from 'lucide-static/icons/zap.svg?raw';

export const ICONS = {
  'arrow-down': arrowDown,
  'arrow-up': arrowUp,
  check: check,
  'chevron-down': chevronDown,
  'chevron-right': chevronRight,
  'circle-check': circleCheck,
  'circle-help': circleHelp,
  'circle-x': circleX,
  clock: clock,
  copy: copy,
  ellipsis: ellipsis,
  'heart-pulse': heartPulse,
  'file-up': fileUp,
  globe: globe,
  info: info,
  inbox: inbox,
  layers: layers,
  'loader-circle': loaderCircle,
  workflow: workflow,
  'chart-gantt': chartGantt,
  pause: pause,
  play: play,
  plus: plus,
  'refresh-cw': refreshCw,
  search: search,
  settings: settings,
  'table-2': table2,
  'triangle-alert': triangleAlert,
  'triangle-exclamation-point': triangleExclamationPoint,
  'undo-2': undo2,
  x: x,
  plug: plug,
  boxes: boxes,
  'arrow-right': arrowRight,
  'columns-3': columns3,
  'sun-moon': sunMoon,
  zap: zap,
} as const satisfies Record<string, string>;

export type IconName = keyof typeof ICONS;
