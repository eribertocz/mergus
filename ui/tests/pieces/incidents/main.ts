import { startPiece } from '../../../src/piece/start';
import { text } from '../../../src/text/messages';
import { SampleList } from '../shared/list';

void startPiece(() => {
  const screen = new SampleList();
  screen.path = '/incidents';
  screen.heading = text('sample-incidents');
  return screen;
});
