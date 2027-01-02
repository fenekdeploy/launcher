import { strings } from '../../lib/strings';
import { fireEvent, render, screen, waitFor, within } from '@testing-library/react';
import { mockIPC } from '@tauri-apps/api/mocks';
import { beforeEach, describe, expect, it } from 'vitest';
import type {
  EarnCabinet,
  EarnJoined,
  EarnRules,
  EarnVideo,
  EarnView as View,
  EarnWithdrawal,
} from '../../lib/contracts';
import { RailEarn } from '../../app/RailEarn';
import { resetEarn } from './earnStore';
import { EarnView } from './EarnView';
import { count, earned, usd } from './money';
import { parseDollars } from './payoutParts';
import { snapshotFixture } from '../../test/fixtures';

const UPDATE = snapshotFixture().update;

type Call = { cmd: string; args: Record<string, unknown> };

const rules: EarnRules = {
  open: false,
  currency: 'USD',
  ratePer1000Micro: 300_000,
  thresholdMicro: 20_000_000,
  windowDays: 30,
  holdDays: 7,
  terms: 1,
  payouts: [
    {
      id: 'usdt-trc20',
      coin: 'USDT',
      network: 'TRON',
      memo: false,
      minMicro: 20_000_000,
      feeMicro: 1_000_000,
    },
    { id: 'ton', coin: 'TON', network: 'TON', memo: true, minMicro: 20_000_000, feeMicro: 0 },
  ],
};

function cabinet(more: Partial<EarnCabinet> = {}): EarnCabinet {
  return {
    visible: true,
    tester: true,
    joined: false,
    terms: 1,
    acceptedTerms: null,
    adult: null,
    status: null,
    balanceMicro: 0,
    availableMicro: 0,
    pendingMicro: 0,
    paidMicro: 0,
    todayMicro: 0,
    thresholdMicro: 20_000_000,
    lines: [],
    code: null,
    link: null,
    channels: [],
    platforms: [],
    videos: [],
    payingMicro: 0,
    payouts: [],
    ...more,
  };
}

const joined = cabinet({
  joined: true,
  acceptedTerms: 1,
  adult: true,
  status: 'active',
  balanceMicro: 12_400_000,
  availableMicro: 12_400_000,
  todayMicro: 1_700_000,
  lines: [{ id: 1, at: 1_793_000_000, kind: 'adjust', amountMicro: 12_400_000, reason: 'Test' }],
});

/** The first of a list the test expects to be there. */
function first(list: HTMLElement[]): HTMLElement {
  const [one] = list;
  if (!one) throw new Error('nothing found');
  return one;
}

function mock(answers: Record<string, unknown>) {
  const calls: Call[] = [];
  mockIPC((cmd, args) => {
    calls.push({ cmd, args: args as Record<string, unknown> });
    const answer = answers[cmd];
    return typeof answer === 'function' ? (answer as (a: unknown) => unknown)(args) : answer;
  });
  return calls;
}

const view = (more: Partial<View> = {}): View => ({
  rules,
  cabinet: cabinet(),
  problem: null,
  ...more,
});

beforeEach(() => {
  resetEarn();
});

describe('money', () => {
  it('cuts cents down and keeps a price whole', () => {
    expect(usd(19_999_999)).toBe('$19.99');
    expect(usd(-1_250_000)).toBe('-$1.25');
    expect(usd(125_000, { price: true })).toBe('$0.125');
    expect(usd(300_000, { price: true })).toBe('$0.30');
    expect(earned(20_000, 300_000)).toBe(6_000_000);
    expect(count(200_000)).toBe('200,000');
  });
});

describe('Earn in the rail', () => {
  it('shows only while the program is open or the player tests it', async () => {
    mock({ earn_view: view({ cabinet: cabinet({ visible: false, tester: false }) }) });
    const { container, unmount } = render(
      <RailEarn account="a" current={false} onOpen={() => undefined} />,
    );
    await waitFor(() => {
      expect(container).toBeEmptyDOMElement();
    });
    unmount();
    resetEarn();
    mock({ earn_view: view() });
    render(<RailEarn account="a" current={false} onOpen={() => undefined} />);
    expect(await screen.findByRole('button', { name: /Earn/ })).toHaveTextContent(
      'Get paid for videos',
    );
  });

  it('shows the balance and today once joined', async () => {
    mock({ earn_view: view({ cabinet: joined }) });
    render(<RailEarn account="a" current onOpen={() => undefined} />);
    const card = await screen.findByRole('button', { name: /Earn/ });
    expect(card).toHaveTextContent('\u2068$12.40\u2069 · +\u2068$1.70\u2069 today');
    expect(card).toHaveAttribute('aria-current', 'page');
  });

  it('stays hidden when the service cannot be reached', async () => {
    const calls = mock({ earn_view: { rules: null, cabinet: null, problem: 'unreachable' } });
    const { container } = render(
      <RailEarn account={null} current={false} onOpen={() => undefined} />,
    );
    await waitFor(() => {
      expect(calls.length).toBe(1);
    });
    expect(container).toBeEmptyDOMElement();
  });
});

describe('Earn', () => {
  it('asks an older launcher to update, with both versions and the update', async () => {
    const calls = mock({
      earn_view: {
        rules: null,
        cabinet: null,
        problem: null,
        outdated: { minimum: '1.0.8', shown: true },
      },
      check_for_update: null,
    });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    expect(await screen.findByText('Update the launcher to use Earn')).toBeInTheDocument();
    expect(screen.getByText('You have 1.0.7. Earn needs 1.0.8 or newer.')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Update' }));
    // No update known yet: the launcher looks for one and its dialog opens.
    await waitFor(() => {
      expect(calls.some((c) => c.cmd === 'check_for_update')).toBe(true);
    });
    expect(screen.getByRole('dialog')).toBeInTheDocument();
  });

  it('welcomes with the price and the calculation', async () => {
    mock({ earn_view: view() });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    expect(
      await screen.findByText(/get \u2068\$0\.30\u2069 for every 1,000 views/),
    ).toBeInTheDocument();
    expect(screen.getByText(/once you reach \u2068\$20\.00\u2069/)).toBeInTheDocument();
    // 20,000 views at $0.30.
    expect(screen.getByText('$6.00')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('radio', { name: '100,000' }));
    expect(screen.getByText('$30.00')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Views per video'), { target: { value: '3000' } });
    expect(screen.getByText('$0.90')).toBeInTheDocument();
  });

  it('shows each platform its own price, YouTube Shorts apart', async () => {
    const kinds = {
      ...rules,
      ratesPer1000Micro: {
        youtube: 300_000,
        shorts: 100_000,
        vk: 250_000,
        twitch: 200_000,
        telegram: 150_000,
      },
    };
    mock({ earn_view: view({ rules: kinds }) });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    expect(
      await screen.findByText(/get up to \u2068\$0\.30\u2069 for every 1,000 views/),
    ).toBeInTheDocument();
    // 20,000 YouTube views at $0.30, then Shorts at $0.10.
    expect(screen.getByText('$6.00')).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Platform'), { target: { value: 'shorts' } });
    expect(screen.getByText('$2.00')).toBeInTheDocument();
    expect(screen.getByText(/At \u2068\$0\.10\u2069 per 1,000/)).toBeInTheDocument();
    fireEvent.change(screen.getByLabelText('Platform'), { target: { value: 'telegram' } });
    expect(screen.getByText('$3.00')).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Start earning' }));
    expect(await screen.findByText('Each platform has its own price')).toBeInTheDocument();
    expect(screen.getByText(/YouTube Shorts \u2068\$0\.10\u2069/)).toBeInTheDocument();
  });

  it('keeps one price and no platform choice when every platform has it', async () => {
    const same = {
      ...rules,
      ratesPer1000Micro: { youtube: 300_000, shorts: 300_000, vk: 300_000, twitch: 300_000 },
    };
    mock({ earn_view: view({ rules: same }) });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    expect(
      await screen.findByText(/get \u2068\$0\.30\u2069 for every 1,000 views/),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText('Platform')).not.toBeInTheDocument();
  });

  it('asks a signed-out player to sign in', async () => {
    let opened = 0;
    mock({
      earn_view: view({ rules: { ...rules, open: true }, cabinet: null, problem: 'signedOut' }),
    });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account={null}
        onOpenAccounts={() => {
          opened++;
        }}
      />,
    );
    fireEvent.click(
      await screen.findByRole('button', { name: 'Sign in to your launcher account' }),
    );
    expect(opened).toBe(1);
  });

  it('joins from the rules with the version read and the age said', async () => {
    const answer: EarnJoined = { result: 'joined', view: view({ cabinet: joined }) };
    const calls = mock({ earn_view: view(), earn_join: answer });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Start earning' }));
    expect(await screen.findByRole('heading', { name: 'Rules' })).toBeInTheDocument();
    expect(screen.getByText('We count views for 30 days')).toBeInTheDocument();
    expect(screen.getByText(/USDT and TON/)).toBeInTheDocument();
    fireEvent.click(screen.getByLabelText('I’m 18 or older'));
    fireEvent.click(screen.getByRole('button', { name: 'Got it, let’s start' }));
    expect(await screen.findByText('$12.40')).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'earn_join')?.args).toEqual({ terms: 1, adult: true });
    expect(screen.getByText('Adjustment')).toBeInTheDocument();
    expect(screen.getByText('\u2068$7.60\u2069 more until you can withdraw')).toBeInTheDocument();
  });

  it('says why joining was refused', async () => {
    for (const [result, text] of [
      ['closed', 'The program isn’t open to this account yet.'],
      ['blocked', 'This account has been blocked from the program.'],
      ['unreachable', 'Something went wrong: the service didn’t respond. Try again.'],
      ['signInAgain', 'Sign in to your launcher account again, then retry.'],
    ] as const) {
      resetEarn();
      mock({ earn_view: view(), earn_join: { result } });
      const { unmount } = render(
        <EarnView
          network="online"
          update={UPDATE}
          appVersion="1.0.7"
          account="a"
          onOpenAccounts={() => undefined}
        />,
      );
      fireEvent.click(await screen.findByRole('button', { name: 'Start earning' }));
      fireEvent.click(await screen.findByRole('button', { name: 'Got it, let’s start' }));
      expect(await screen.findByText(text)).toBeInTheDocument();
      unmount();
    }
  });

  it('asks to agree again when the rules changed', async () => {
    mock({ earn_view: view({ rules: { ...rules, terms: 2 }, cabinet: { ...joined, terms: 2 } }) });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Read the new rules' }));
    expect(await screen.findByText('Rules version 2')).toBeInTheDocument();
  });

  it('offers to try again when the service is down', async () => {
    const calls = mock({ earn_view: { rules: null, cabinet: null, problem: 'unreachable' } });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Try again' }));
    await waitFor(() => {
      expect(calls.filter((c) => c.cmd === 'earn_view').length).toBeGreaterThanOrEqual(3);
    });
  });
});

const NOW = Math.floor(Date.now() / 1000);

function video(more: Partial<EarnVideo> = {}): EarnVideo {
  return {
    id: 7,
    platform: 'youtube',
    url: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
    title: 'My review',
    state: 'counting',
    problem: '',
    note: '',
    added: NOW - 86_400,
    published: NOW - 86_400 * 10,
    windowEnd: NOW + 86_400 * 20,
    views: 12_000,
    earnedMicro: 3_600_000,
    checked: NOW - 600,
    recheckAt: null,
    ...more,
  };
}

const creator = cabinet({
  ...joined,
  code: 'abc2345',
  link: 'https://go.fenek.to/r/abc2345',
  channels: [{ platform: 'youtube', title: 'Ann plays', linked: NOW - 86_400 * 3 }],
  platforms: [
    { id: 'youtube', count: true },
    { id: 'vk', count: false },
    { id: 'twitch', count: true },
  ],
  videos: [
    video(),
    video({
      id: 8,
      title: '',
      platform: 'twitch',
      url: 'https://www.twitch.tv/videos/123',
      state: 'fix',
      problem: 'no-link',
      windowEnd: null,
      views: 0,
      earnedMicro: 0,
      recheckAt: NOW - 10,
    }),
    video({ id: 9, state: 'fix', problem: 'two-links', recheckAt: NOW + 3000 }),
    video({
      id: 10,
      title: 'Short one',
      kind: 'shorts',
      views: 500,
      earnedMicro: 50_000,
      level: { permille: 1375, from: 'language:hi,clicks:300,installs:40,plays:1' },
    }),
  ],
});

describe('Earn videos', () => {
  it('shows the line to copy, the channels and each video with its state', async () => {
    mock({ earn_view: view({ cabinet: creator }) });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    expect(await screen.findByText('https://go.fenek.to/r/abc2345')).toBeInTheDocument();
    expect(screen.getByText('2 videos need fixing. Check “My videos”.')).toBeInTheDocument();
    expect(screen.getByText('Ann plays')).toBeInTheDocument();
    // Why a video earns what it does: its price level and what told it.
    expect(
      screen.getByText(
        /^Pay rate ×\u2068?1\.38\u2069? · language: Hindi · 300 clicks · 40 installs · 1 first launch$/,
      ),
    ).toBeInTheDocument();
    // Channels link by the link in a video: the platform sign-in is hidden.
    expect(screen.getByText(/New channels are added on their own/)).toBeInTheDocument();
    expect(screen.queryByRole('button', { name: /^Link / })).not.toBeInTheDocument();
    expect(screen.getAllByText('Counting').length).toBe(2);
    expect(screen.getByText('Video on Twitch')).toBeInTheDocument();
    expect(
      screen.getByText('Your link isn’t in the description or title. Add it, then check again.'),
    ).toBeInTheDocument();
    expect(screen.getByText(/links from two program members/)).toBeInTheDocument();
    expect(screen.getByText(/^YouTube Shorts ·/)).toBeInTheDocument();
    expect(screen.getAllByText('20 days left').length).toBe(2);
    // The views of the counting videos in the totals.
    expect(screen.getByText('12,500')).toBeInTheDocument();
    // A check again only once its hour is over.
    expect(screen.getByRole('button', { name: 'Check again' })).toBeEnabled();
    expect(screen.getByText(/^You can check again after/)).toBeInTheDocument();
  });

  it('adds a video and says why one is refused', async () => {
    const added = cabinet({ ...creator, videos: [video({ id: 10, title: 'Fresh one' })] });
    let answer: unknown = { result: 'notAVideo' };
    const calls = mock({
      earn_view: view({ cabinet: { ...creator, videos: [] } }),
      earn_add_video: () => answer,
    });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    const input = await screen.findByLabelText('Link to your video');
    expect(
      screen.getByText(
        'Next step: post a video with your link in the description, then add it below.',
      ),
    ).toBeInTheDocument();
    fireEvent.change(input, { target: { value: '  https://example.com/x  ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    expect(
      await screen.findByText(
        'This isn’t a link to a YouTube, VK Video, Rutube or Twitch video, a Twitch clip, a VK post or a post in a public Telegram channel.',
      ),
    ).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'earn_add_video')?.args).toEqual({
      url: 'https://example.com/x',
    });
    answer = { result: 'done', view: view({ cabinet: added }) };
    fireEvent.change(input, { target: { value: 'https://youtu.be/dQw4w9WgXcQ' } });
    fireEvent.click(screen.getByRole('button', { name: 'Add' }));
    expect(await screen.findByText('Fresh one')).toBeInTheDocument();
    expect(input).toHaveValue('');
  });

  it('says what a new channel needs when there is none yet', async () => {
    mock({ earn_view: view({ cabinet: { ...creator, channels: [], videos: [] } }) });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    expect(await screen.findByText(/No channels yet\. Your channel will/)).toBeInTheDocument();
    // No step to link a channel first: adding a video is the next step.
    expect(screen.getByText(/^Next step: post a video/)).toBeInTheDocument();
  });

  it('asks for a new check and opens a video', async () => {
    const calls = mock({
      earn_view: view({ cabinet: creator }),
      earn_recheck: { result: 'wait', retryAt: NOW + 3600 },
      earn_open_video: null,
    });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    fireEvent.click(first(await screen.findAllByRole('button', { name: /Check again/ })));
    expect(await screen.findByText(/You can check again after/)).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'earn_recheck')?.args).toEqual({ id: 8 });
    fireEvent.click(first(screen.getAllByRole('button', { name: 'Open' })));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'earn_open_video')?.args).toEqual({
        platform: 'youtube',
        url: 'https://www.youtube.com/watch?v=dQw4w9WgXcQ',
      });
    });
  });
});

const TX = '9f0c3a8e0b5d4c2a1f6e7d8c9b0a1f2e3d4c5b6a7f8e9d0c1b2a3f4e5d6c7b8a';
const ADDRESS = 'TR7NHqjeKQxGTCi8q8ZY4pL8otSzgjLj6t';

function withdrawal(more: Partial<EarnWithdrawal> = {}): EarnWithdrawal {
  return {
    id: 3,
    rail: 'usdt-trc20',
    coin: 'USDT',
    network: 'TRON',
    address: ADDRESS,
    memo: '',
    amountMicro: 25_000_000,
    feeMicro: 1_000_000,
    state: 'waiting',
    asked: NOW - 600,
    done: null,
    tx: null,
    txUrl: null,
    coinAmount: null,
    note: '',
    ...more,
  };
}

const rich = cabinet({ ...creator, balanceMicro: 30_000_000, availableMicro: 30_000_000 });

describe('Earn payouts', () => {
  it('reads dollars as typed, in whole cents only', () => {
    expect(parseDollars('25')).toBe(25_000_000);
    expect(parseDollars(' 25,5 ')).toBe(25_500_000);
    expect(parseDollars('0.07')).toBe(70_000);
    for (const junk of ['', '-1', '1e3', '25.555', '25.', '.5', '1 000', '$5', '١٢']) {
      expect(parseDollars(junk)).toBeNull();
    }
  });

  it('waits for enough money, then asks for a payout on one form', async () => {
    mock({ earn_view: view({ cabinet: creator }) });
    const { unmount } = render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    expect(await screen.findByRole('button', { name: 'Withdraw' })).toBeDisabled();
    unmount();

    resetEarn();
    const sent = cabinet({
      ...rich,
      balanceMicro: 5_000_000,
      availableMicro: 5_000_000,
      payingMicro: 25_000_000,
      payouts: [withdrawal()],
    });
    let answer: unknown = { result: 'address' };
    const calls = mock({
      earn_view: view({ cabinet: rich }),
      earn_payout: () => answer,
    });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Withdraw' }));
    const amount = await screen.findByLabelText('How much, in dollars');
    expect(amount).toHaveValue('30.00');
    expect(screen.getByText('\u2068$29.00\u2069 in USDT')).toBeInTheDocument();
    fireEvent.change(amount, { target: { value: '25' } });
    fireEvent.change(screen.getByLabelText('Wallet address'), {
      target: { value: ` ${ADDRESS} ` },
    });
    fireEvent.click(screen.getByRole('button', { name: /Withdraw .*25\.00/ }));
    expect(
      await screen.findByText(
        'That’s not a \u2068TRON\u2069 address. Copy it from your wallet again.',
      ),
    ).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'earn_payout')?.args).toEqual({
      rail: 'usdt-trc20',
      address: ADDRESS,
      memo: '',
      amountMicro: 25_000_000,
    });
    // More than is free never leaves the form.
    fireEvent.change(amount, { target: { value: '31' } });
    fireEvent.click(screen.getByRole('button', { name: /Withdraw .*31\.00/ }));
    expect(await screen.findByText(/is available to withdraw/)).toBeInTheDocument();
    expect(calls.filter((c) => c.cmd === 'earn_payout')).toHaveLength(1);

    answer = { result: 'done', view: view({ cabinet: sent }) };
    fireEvent.change(amount, { target: { value: '25' } });
    fireEvent.click(screen.getByRole('button', { name: /Withdraw .*25\.00/ }));
    expect(
      await screen.findByText(
        'Waiting for someone on our team to send it. You can cancel it until then.',
      ),
    ).toBeInTheDocument();
    expect(screen.queryByLabelText('Wallet address')).not.toBeInTheDocument();
    expect(screen.getByRole('button', { name: 'Withdraw' })).toBeDisabled();
    expect(
      screen.getByText(
        'A payout is already on its way. You can request a new one once it’s sent or cancelled.',
      ),
    ).toBeInTheDocument();
  });

  it('asks for a memo only where the network has one', async () => {
    mock({ earn_view: view({ cabinet: rich }) });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Withdraw' }));
    await screen.findByLabelText('Wallet address');
    expect(screen.queryByLabelText('Memo or comment')).not.toBeInTheDocument();
    fireEvent.click(screen.getByRole('combobox'));
    fireEvent.click(await screen.findByRole('option', { name: 'TON TON' }));
    expect(await screen.findByLabelText('Memo or comment')).toBeInTheDocument();
    expect(screen.getByText(/at the rate on the day it’s sent/)).toBeInTheDocument();
  });

  it('cancels a waiting payout and opens a sent one on its explorer', async () => {
    const url = `https://tronscan.org/#/transaction/${TX}`;
    const calls = mock({
      earn_view: view({
        cabinet: cabinet({
          ...rich,
          paidMicro: 25_000_000,
          payouts: [
            withdrawal({ id: 4 }),
            withdrawal({ state: 'sent', done: NOW, tx: TX, txUrl: url, coinAmount: '24' }),
            withdrawal({ id: 2, state: 'refused', done: NOW, note: 'bought views' }),
          ],
        }),
      }),
      earn_cancel_payout: { result: 'state' },
      earn_open_tx: null,
    });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
    expect(await screen.findByText('\u206824\u2069 USDT sent')).toBeInTheDocument();
    expect(
      screen.getByText('The money is back in your balance. Reason: \u2068bought views\u2069'),
    ).toBeInTheDocument();
    fireEvent.click(screen.getByRole('button', { name: 'Cancel payout' }));
    expect(
      await screen.findByText('This payout is already being sent, so it can’t be cancelled.'),
    ).toBeInTheDocument();
    expect(calls.find((c) => c.cmd === 'earn_cancel_payout')?.args).toEqual({ id: 4 });
    fireEvent.click(screen.getByRole('button', { name: 'Transaction' }));
    await waitFor(() => {
      expect(calls.find((c) => c.cmd === 'earn_open_tx')?.args).toEqual({ url });
    });
  });
});

describe('every refusal of Earn', () => {
  const screenOf = (cabinetNow: EarnCabinet, answers: Record<string, unknown> = {}) => {
    mock({ earn_view: view({ cabinet: cabinetNow }), ...answers });
    render(
      <EarnView
        network="online"
        update={UPDATE}
        appVersion="1.0.7"
        account="a"
        onOpenAccounts={() => undefined}
      />,
    );
  };

  it('says what is wrong with each video', async () => {
    const p = strings.earn.videos.problem;
    const fixes = {
      'link-channel': p.linkChannel,
      'too-many-channels': p.tooManyChannels,
      gone: p.gone,
      'not-yours': p.notYours,
      forwarded: p.forwarded,
      'before-joining': p.beforeJoining,
      'not-joined': p.notJoined,
    };
    screenOf({
      ...creator,
      videos: [
        ...Object.keys(fixes).map((problem, i) =>
          video({ id: 20 + i, title: `Video ${String(i)}`, state: 'fix', problem }),
        ),
        video({ id: 40, title: 'Checked now', state: 'checking' }),
        video({ id: 41, title: 'With a person', state: 'review' }),
        video({ id: 42, title: 'Too late', state: 'rejected', problem: 'window-over' }),
        video({ id: 43, title: 'Done', state: 'closed' }),
      ],
    });
    for (const text of [...Object.values(fixes), p.review, p.checking, p.windowOver])
      expect((await screen.findAllByText(text))[0]).toBeInTheDocument();
  });

  it('says why a video was not taken', async () => {
    const d = strings.earn.videos.done;
    let result = 'later';
    screenOf(creator, { earn_add_video: () => ({ result }) });
    const input = await screen.findByLabelText('Link to your video');
    for (const word of [
      'later',
      'taken',
      'tooMany',
      'notReady',
      'platform',
      'missing',
      'closed',
      'notJoined',
      'blocked',
      'unreachable',
    ] as const) {
      result = word;
      fireEvent.change(input, { target: { value: 'https://youtu.be/dQw4w9WgXcQ' } });
      fireEvent.click(screen.getByRole('button', { name: 'Add' }));
      expect(await screen.findByText(d[word])).toBeInTheDocument();
    }
  });

  it('says why a payout was not taken', async () => {
    const p = strings.earn.payout.problem;
    let result = 'rail';
    screenOf(
      { ...creator, balanceMicro: 30_000_000, availableMicro: 30_000_000 },
      { earn_payout: () => ({ result }) },
    );
    fireEvent.click(await screen.findByRole('button', { name: 'Withdraw' }));
    const address = await screen.findByLabelText('Wallet address');
    for (const word of [
      'memo',
      'rail',
      'open',
      'terms',
      'tooMany',
      'closed',
      'notJoined',
      'blocked',
      'held',
      'missing',
      'unreachable',
    ] as const) {
      result = word;
      fireEvent.change(address, { target: { value: 'TJRabPrwbZy45sbavfcjinPJC18kjpRTv8' } });
      fireEvent.click(screen.getByRole('button', { name: /^Withdraw .*30\.00/ }));
      expect(await screen.findByText(p[word])).toBeInTheDocument();
    }
    const amount = screen.getByLabelText('How much, in dollars');
    fireEvent.change(amount, { target: { value: 'many' } });
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: /^Withdraw/ }));
    fireEvent.change(amount, { target: { value: '2' } });
    fireEvent.click(within(screen.getByRole('dialog')).getByRole('button', { name: /^Withdraw/ }));
  });
});
