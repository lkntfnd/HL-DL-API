import { readPrefs } from '../state/prefs';
import { applyScheme, DEFAULT_THEME, isThemeId } from './themes';

const stored = readPrefs().theme;
const id = isThemeId(stored) ? stored : DEFAULT_THEME;
document.documentElement.dataset['theme'] = id;
applyScheme(id);
