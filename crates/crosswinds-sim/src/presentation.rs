//! Read-only match views for clients presenting an authoritative game.

use glam::Vec3;
pub use glam::Vec3 as Position;

use crate::{
    AbilityState, AnchorState, CampBuffKind, CampId, CampTimerView, CastView, CcMask, Combatant,
    HeroId, HeroInstanceId, HeroState, MatchState, Minion, NeutralKind, NeutralUnit, PlacedZone,
    ProjectileFrame, Shockwave, StatusEffect, Team, ZoneKind,
};

pub struct HeroView {
    pub id: HeroInstanceId,
    pub kit: HeroId,
    pub team: Team,
    pub position: Vec3,
    pub facing: Vec3,
    pub health: f32,
    pub max_health: f32,
    pub mana: f32,
    pub max_mana: f32,
    pub shield: f32,
    pub slowed: bool,
    pub cc_mask: CcMask,
    pub level: u32,
    pub xp: f32,
    pub skill_points: u32,
    pub respawn_seconds: f32,
    pub attack_cooldown: f32,
    pub attack_pose: f32,
    pub attack_serial: u32,
    pub priority_parcel_ready: bool,
    pub revealed_to_viewer: bool,
    pub hidden_in_bush: bool,
    pub dashing: bool,
    pub camp_buffs: Vec<(CampBuffKind, f32)>,
    pub abilities: [AbilityState; 4],
    pub cast: Option<CastView>,
}

pub struct NeutralView {
    pub id: u32,
    pub camp: CampId,
    pub kind: NeutralKind,
    pub position: Vec3,
    pub previous: Vec3,
    pub facing: Vec3,
    pub health: f32,
    pub max_health: f32,
    pub attack_pose: f32,
    pub leashing: bool,
    pub cc_mask: CcMask,
    pub boss_telegraph: Option<(Vec3, f32, u8)>,
}

pub struct CampaignBargeView {
    pub id: u32,
    pub team: Team,
    pub position: Vec3,
    pub facing: Vec3,
    pub health: f32,
    pub max_health: f32,
}

pub struct MinionView {
    pub kind: crate::MinionKind,
    pub id: u32,
    pub team: Team,
    pub position: Vec3,
    pub previous: Vec3,
    pub facing: Vec3,
    pub health: f32,
    pub pose: f32,
    pub slowed: bool,
}

pub struct TowerView {
    pub id: u32,
    pub health: f32,
    pub telegraph: Option<(Vec3, f32)>,
}

pub struct ZoneView {
    pub id: u32,
    pub owner: Combatant,
    pub center: Vec3,
    pub radius: f32,
    pub remaining: f32,
    pub kind: ZoneKind,
}

pub struct ShockwaveView {
    pub id: u32,
    pub owner: Combatant,
    pub origin: Vec3,
    pub radius: f32,
    pub max_radius: f32,
}

impl MatchState {
    pub fn replace_hero_views(
        &mut self,
        local: HeroView,
        remotes: impl IntoIterator<Item = HeroView>,
    ) {
        let apply = |hero: &mut HeroState, frame: HeroView| {
            if hero.instance != frame.id
                || hero.definition.id != frame.kit
                || hero.team != frame.team
            {
                *hero = HeroState::at_spawn(frame.id, frame.kit, frame.team, &self.map);
            }
            if !frame.hidden_in_bush {
                hero.previous_position = if hero.hidden_from_viewer {
                    frame.position
                } else {
                    hero.position
                };
                hero.position = frame.position;
                hero.facing = frame.facing;
            }
            hero.hidden_from_viewer = frame.hidden_in_bush;
            hero.set_replica_express_dashing(frame.dashing);
            hero.health = frame.health;
            hero.replica_max_health = (frame.max_health > 0.0).then_some(frame.max_health);
            hero.mana = frame.mana;
            hero.replica_max_mana = (frame.max_mana > 0.0).then_some(frame.max_mana);
            hero.level = frame.level;
            hero.xp = frame.xp;
            hero.skill_points = frame.skill_points;
            hero.respawn_at = (frame.health <= 0.0).then_some(self.time + frame.respawn_seconds);
            hero.attack_cooldown = frame.attack_cooldown;
            hero.attack_serial = frame.attack_serial;
            if let Some(streak) = hero.pip_streak_mut() {
                streak.set_replica_ready(frame.priority_parcel_ready);
            }
            hero.replica_attack_pose = Some(frame.attack_pose);
            for (state, view) in hero.ability_states.iter_mut().zip(frame.abilities) {
                *state = view;
            }
            hero.replica_cast = frame.cast;
            hero.statuses.clear();
            hero.cc.apply_replica_mask(frame.cc_mask);
            if frame.revealed_to_viewer {
                hero.statuses.push(StatusEffect::Revealed {
                    to: frame.team.opponent(),
                    remaining: 1.0,
                });
            }
            if frame.shield > 0.0 {
                hero.statuses.push(StatusEffect::Shield {
                    amount: frame.shield,
                    remaining: 1.0,
                });
            }
            if frame.slowed || frame.cc_mask.slowed {
                hero.statuses.push(StatusEffect::Slowed {
                    multiplier: 0.45,
                    remaining: 1.0,
                });
            }
            for (kind, remaining) in frame.camp_buffs {
                if remaining > 0.0 {
                    hero.statuses
                        .push(StatusEffect::CampBuff { kind, remaining });
                }
            }
        };
        apply(&mut self.hero, local);
        let mut remotes = remotes.into_iter();
        if let Some(first) = remotes.next() {
            apply(&mut self.enemy, first);
        } else {
            self.enemy.health = 0.0;
        }
        let mut present = [false; crate::SEAT_COUNT];
        for frame in remotes {
            let id = frame.id;
            if let Some(hero) = self.other_heroes.entry_or_insert_with(id, || {
                HeroState::at_spawn(id, frame.kit, frame.team, &self.map)
            }) {
                apply(hero, frame);
                if let Some(flag) = present.get_mut(usize::from(id.0)) {
                    *flag = true;
                }
            }
        }
        for (index, keep) in present.into_iter().enumerate() {
            if !keep {
                self.other_heroes.remove(HeroInstanceId(index as u8));
            }
        }
    }

    pub fn replace_field_views(
        &mut self,
        anchor: AnchorState,
        cores: [(f32, bool); 2],
        minions: impl IntoIterator<Item = MinionView>,
        towers: impl IntoIterator<Item = TowerView>,
        projectiles: impl IntoIterator<Item = ProjectileFrame>,
        zones: impl IntoIterator<Item = ZoneView>,
    ) {
        self.anchor = anchor;
        [self.tide_core, self.gale_core] = cores.map(|(health, _)| health);
        self.replica_core_protection = Some(cores.map(|(_, protected)| protected));
        self.waves.units.clear();
        self.waves
            .units
            .extend(minions.into_iter().map(Minion::replica));
        self.waves.units.sort_unstable_by_key(Minion::id);
        for tower in &mut self.towers {
            tower.mirror(0.0, None);
        }
        for frame in towers {
            if let Some(tower) = self.towers.get_mut(frame.id as usize) {
                tower.mirror(frame.health, frame.telegraph);
            }
        }
        self.replica_projectiles.clear();
        self.replica_projectiles.extend(projectiles);
        self.zones.clear();
        self.zones.extend(zones.into_iter().map(|frame| PlacedZone {
            id: frame.id,
            center: frame.center,
            radius: frame.radius,
            remaining: frame.remaining,
            kind: frame.kind,
            owner: frame.owner,
            until_pulse: 0.0,
            damage: 0.0,
        }));
    }

    pub fn replace_shockwave_views(&mut self, waves: impl IntoIterator<Item = ShockwaveView>) {
        self.shockwaves.clear();
        self.shockwaves.extend(waves.into_iter().map(|view| {
            let mut wave = Shockwave::new(view.origin, 1.0, view.owner);
            wave.id = view.id;
            wave.radius = view.radius;
            wave.max_radius = view.max_radius;
            wave
        }));
    }

    pub fn replace_neutral_views(
        &mut self,
        neutrals: impl IntoIterator<Item = NeutralView>,
        timers: impl IntoIterator<Item = CampTimerView>,
    ) {
        let mut units: Vec<NeutralUnit> = neutrals.into_iter().map(NeutralUnit::replica).collect();
        units.sort_unstable_by_key(NeutralUnit::id);
        self.jungle.replica_units = Some(units);
        self.jungle.replica_timers = Some(timers.into_iter().collect());
    }

    pub fn set_replica_campaign_barge(&mut self, view: Option<CampaignBargeView>) {
        self.jungle.replica_campaign_barge = Some(view.map(crate::CampaignBarge::replica));
    }
}
