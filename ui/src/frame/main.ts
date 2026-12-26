import { start } from '../tokens/preferences';
import { App } from './app';

const app = new App();
app.preferences = start(() => {
  app.requestUpdate();
});
document.body.prepend(app);
