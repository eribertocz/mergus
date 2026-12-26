import '../components';
import '../frame/navigation';
import { start } from '../tokens/preferences';
import { Catalog } from './catalog';

const catalog = document.querySelector('mg-catalog');
if (catalog instanceof Catalog) catalog.preferences = start();
