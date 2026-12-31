/**
 * Copyright (c) 2014-present AkiVer (MIT License)
 * Adapted from akiver/cs-demo-manager (MIT) @ b0d3258
 * 上游路径：src/common/video/sequences/build-players-rounds-sequences.ts
 * 已剥离：csdm/node/settings/settings 的 VideoSettings 换成本地 CsdmSequenceSettings（../settings.ts）。
 * 逻辑与上游一致：每名玩家 × 每个回合一条；玩家本回合死亡则片段止于死亡 tick，否则止于回合结束 tick。
 */
import type { Sequence } from '../types/sequence.ts';
import type { Match } from '../types/match.ts';
import type { CsdmSequenceSettings } from '../settings.ts';
import { buildPlayersOptions } from './build-players-options.ts';

type Options = {
  match: Match;
  steamIds: string[];
  rounds: number[];
  startSecondsBeforeEvent: number;
  endSecondsAfterEvent: number;
  settings: CsdmSequenceSettings;
  firstSequenceNumber: number;
  // Steam IDs of the players whose voices must be heard, falls back to the "player voices" setting when undefined.
  voiceSteamIds?: string[];
};

export function buildPlayersRoundsSequences({
  match,
  steamIds,
  rounds,
  startSecondsBeforeEvent,
  endSecondsAfterEvent,
  settings,
  firstSequenceNumber,
  voiceSteamIds,
}: Options) {
  const sequences: Sequence[] = [];
  const playersOptions = buildPlayersOptions({
    players: match.players,
    highlightedSteamIds: steamIds,
    voiceSteamIds,
    playerVoicesEnabled: settings.playerVoicesEnabled,
  });
  const playerVoicesEnabled = playersOptions.some((options) => options.isVoiceEnabled);
  const startSecondsBeforeEventTick = startSecondsBeforeEvent;
  const endSecondsAfterEventTick = endSecondsAfterEvent;

  for (const steamId of steamIds) {
    for (const round of match.rounds) {
      if (rounds.length > 0 && !rounds.includes(round.number)) {
        continue;
      }
      const playerDeath = match.kills.find((kill) => {
        return kill.roundNumber === round.number && kill.victimSteamId === steamId;
      });
      const endTick = playerDeath ? playerDeath.tick : round.endTick;
      const startTick = round.freezetimeEndTick - match.tickrate * startSecondsBeforeEventTick;

      sequences.push({
        number: firstSequenceNumber + sequences.length,
        startTick,
        endTick: endTick + match.tickrate * endSecondsAfterEventTick,
        showOnlyDeathNotices: settings.showOnlyDeathNotices,
        deathNoticesDuration: settings.deathNoticesDuration,
        showXRay: settings.showXRay,
        showAssists: settings.showAssists,
        recordAudio: settings.recordAudio,
        playerVoicesEnabled,
        playersOptions,
        playerCameras: [
          {
            tick: startTick,
            playerSteamId: steamId,
            playerName: match.players.find((player) => player.steamId === steamId)?.name ?? '',
          },
        ],
        cameras: [],
      });
    }
  }

  return sequences;
}
