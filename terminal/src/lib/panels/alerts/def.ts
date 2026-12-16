import { definePanel } from '../define';

export type AlertsTab = 'recent' | 'rules' | 'delivery';

export type AlertsSettings = {
  tab: AlertsTab;
};

export default definePanel({
  kind: 'ALERTS',
  mnemonic: 'ALERTS',
  title: 'Alerts',
  description: 'Alert rules from the server and the alerts they fired.',
  symbolScoped: false,
  topics: [],
  defaultSettings: { tab: 'recent' } as AlertsSettings,
  fields: {
    tab: {
      type: 'enum',
      label: 'View',
      hidden: true,
      options: [
        { value: 'recent', label: 'Recent' },
        { value: 'rules', label: 'Rules' },
        { value: 'delivery', label: 'Delivery' },
      ],
    },
  },
  component: () => import('./Alerts.svelte'),
});
