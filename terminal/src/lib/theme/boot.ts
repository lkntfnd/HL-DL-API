import { readPrefs } from '../state/prefs';
import { DEFAULT_THEME, isThemeId } from './themes';

const stored = readPrefs().theme;
document.documentElement.dataset['theme'] = isThemeId(stored) ? stored : DEFAULT_THEME;
