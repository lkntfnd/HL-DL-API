import { definePanel } from '../define';

export default definePanel({
  kind: 'WALLET',
  mnemonic: 'WALLET',
  title: 'Wallet inspector',
  symbolScoped: false,
  topics: [],
  defaultSettings: { address: '' as string },
  fields: {
    address: {
      type: 'text',
      label: 'Wallet address',
      pattern: /^0x[0-9a-fA-F]{40}$/,
      placeholder: '0x followed by 40 hex characters',
    },
  },
  component: () => import('../Placeholder.svelte'),
});
