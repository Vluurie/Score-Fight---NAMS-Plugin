# Score Fight Ruby Configuration
# Edit and save this file to hot-reload settings without recompiling.
# You can also override it from a script placed in nams/scripts/*.rb.

begin
  ScoreFight.reset_config

  # Combat and round settings (active only inside pe10 / score_fight)
  ScoreFight.set_player_attack(1.0)    # player damage dealt multiplier
  ScoreFight.set_player_defense(1.0)   # > 1.0 = player takes less damage
  ScoreFight.set_enemy_attack(1.0)     # enemy damage dealt multiplier
  ScoreFight.set_enemy_defense(1.0)    # > 1.0 = enemies take less damage
  ScoreFight.set_enemy_hp(1.0)         # enemy max HP multiplier
  ScoreFight.set_enemy_level(0)        # 0 = match player level, 1..99 = fixed level
  ScoreFight.set_round_duration(300.0) # seconds (5.0..3600.0)

  # Custom waves (optional: uncomment to replace the default 18 Factory waves)
  # How waves work:
  #   - Waves run in ascending order (1, 2, ...) and loop back to the first wave.
  #   - The next wave spawns automatically once all enemies in the current wave are defeated.
  #   - Enemy assets preload automatically before each wave spawns (10s timeout per bad ID).
  #
  # Arena coordinates (Factory floor):
  #   - Center: (-648.0, 0.5, 451.0)
  #   - Safe floor bounds: x = -668..-628, z = 433..469, y = 0.5
  #   - Player spawn: (-648.3, 0.0, 464.05) facing -Z
  #
  # Placement methods (all enemies spawn facing the player):
  #   - add_enemy(wave, obj_id, count)
  #       Even ring around arena center (radius 10 for 1-3, 14 for 4-8, 17 for 9+ enemies).
  #   - add_enemy_variant(wave, obj_id, count, set_type)
  #       Same auto ring placement with a specific enemy set_type variant.
  #   - add_enemy_at(wave, obj_id, x, y, z, set_type)
  #       Spawns 1 enemy at the exact (x, y, z) coordinates you pass.
  #
  # Common enemy IDs (from EmList.bxm):
  #   em0000 = Small Stubby            em0010 = Medium Biped
  #   em0020 = Multi-leg Medium Model  em0030 = Small Flyer
  #   em0040 = Goliath Biped           em0050 = Small Biped
  #   em0060 = Medium Quadruped        em0080 = Reverse-jointed Goliath
  #   em0110 = Goliath Tank            em0120 = Goliath Flyer
  #   em2001 = Small Sphere
  #
  # ScoreFight.clear_waves
  # ScoreFight.add_enemy(1, "em0000", 4)                      # wave 1: 4 Stubbies on auto ring
  # ScoreFight.add_enemy_variant(1, "em0010", 2, 1)           # wave 1: 2 Medium Bipeds (variant 1) on same ring
  # ScoreFight.add_enemy_at(2, "em0040", -648.0, 0.5, 445.0, 0) # wave 2: 1 Goliath Biped in front of player
rescue NameError => e
  Nams.log("score_fight_config: #{e}")
end
