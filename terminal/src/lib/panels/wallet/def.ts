import { definePanel } from '../define';

export type WalletTab = 'positions' | 'orders' | 'fills' | 'flow';

export type WalletSettings = { address: string };

export default definePanel({
  kind: 'WALLET',
  mnemonic: 'WALLET',
  title: 'Wallet inspector',
  description: 'Positions, orders, fills and flow of one wallet.',
  symbolScoped: false,
  topics: [],
  defaultSettings: { address: '' } as WalletSettings,
  fields: {
    address: {
      type: 'text',
      label: 'Wallet address',
      pattern: /^0x[0-9a-fA-F]{40}$/,
      placeholder: '0x followed by 40 hex characters',
    },
  },
  component: () => import('./Wallet.svelte'),
});
