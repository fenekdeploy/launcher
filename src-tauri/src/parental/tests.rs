use chrono::FixedOffset;

use super::*;

/// Moscow time: no daylight saving, so the days are plain.
fn msk() -> FixedOffset {
    FixedOffset::east_opt(3 * 3600).unwrap()
}

/// 2026-11-16 is a Monday, 2026-11-21 a Saturday.
fn at(day: &str, hour: u32, minute: u32) -> DateTime<FixedOffset> {
    let day: NaiveDate = day.parse().unwrap();
    msk()
        .from_local_datetime(&day.and_hms_opt(hour, minute, 0).unwrap())
        .unwrap()
}

fn with(rules: Rules) -> Stored {
    Stored {
        pin: Some(pin::hash(&SecretString::new("4826")).unwrap()),
        rules,
        ..Stored::default()
    }
}

fn limits(weekday: u32, weekend: u32) -> Rules {
    Rules {
        weekday_minutes: Some(weekday),
        weekend_minutes: Some(weekend),
        ..Rules::default()
    }
}

#[test]
fn the_limit_counts_weekdays_and_weekends_apart() {
    let stored = with(limits(60, 120));
    let monday = today(&stored, &at("2026-11-16", 15, 0), 40 * 60);
    assert_eq!(monday.left, Some(20));
    assert!(monday.closed.is_none());
    let saturday = today(&stored, &at("2026-11-21", 15, 0), 40 * 60);
    assert_eq!(saturday.left, Some(80));
}

#[test]
fn a_used_limit_closes_play_until_tomorrow() {
    let stored = with(limits(60, 60));
    let now = at("2026-11-16", 18, 0);
    let t = today(&stored, &now, 61 * 60);
    let closed = t.closed.unwrap();
    assert_eq!(closed.reason, ClosedReason::Limit);
    assert_eq!(
        closed.until,
        at("2026-11-17", 0, 0).with_timezone(&chrono::Utc)
    );
    assert_eq!(t.left, Some(0));
}

#[test]
fn bedtime_closes_play_and_opens_in_the_morning() {
    let stored = with(Rules {
        bedtime: Some(Bedtime {
            from: 21 * 60 + 30,
            to: 7 * 60,
        }),
        ..Rules::default()
    });
    let late = today(&stored, &at("2026-11-16", 22, 0), 0);
    let closed = late.closed.unwrap();
    assert_eq!(closed.reason, ClosedReason::Bedtime);
    assert_eq!(
        closed.until,
        at("2026-11-17", 7, 0).with_timezone(&chrono::Utc)
    );
    // After midnight it opens the same morning.
    let night = today(&stored, &at("2026-11-17", 3, 0), 0);
    assert_eq!(
        night.closed.unwrap().until,
        at("2026-11-17", 7, 0).with_timezone(&chrono::Utc)
    );
    // In the evening what is left ends at bedtime.
    let evening = today(&stored, &at("2026-11-16", 21, 0), 0);
    assert!(evening.closed.is_none());
    assert_eq!(evening.left, Some(30));
}

#[test]
fn a_limit_used_up_with_bedtime_opens_when_bedtime_ends() {
    let stored = with(Rules {
        bedtime: Some(Bedtime {
            from: 21 * 60,
            to: 7 * 60,
        }),
        ..limits(60, 60)
    });
    let t = today(&stored, &at("2026-11-16", 16, 0), 90 * 60);
    let closed = t.closed.unwrap();
    assert_eq!(closed.reason, ClosedReason::Limit);
    assert_eq!(
        closed.until,
        at("2026-11-17", 7, 0).with_timezone(&chrono::Utc)
    );
}

#[test]
fn last_59_seconds_before_bedtime_or_pass_end_do_not_trigger_daily_limit() {
    let at_hms = |day: &str, hour: u32, minute: u32, second: u32| {
        let day: NaiveDate = day.parse().unwrap();
        msk()
            .from_local_datetime(&day.and_hms_opt(hour, minute, second).unwrap())
            .unwrap()
    };
    let stored = with(Rules {
        bedtime: Some(Bedtime {
            from: 13 * 60,
            to: 15 * 60,
        }),
        ..limits(60, 60)
    });
    // 30 seconds before a daytime quiet window, with full 60m daily limit remaining.
    let before_bed = today(&stored, &at_hms("2026-11-16", 12, 59, 30), 0);
    assert_eq!(before_bed.closed, None);
    assert_eq!(before_bed.left, Some(1));

    // 30 seconds before a parent's bedtime pass expires, with full 60m daily limit remaining.
    let mut with_pass = stored;
    with_pass.extra = Some(Extra {
        day: "2026-11-16".into(),
        minutes: 0,
        pass_until: at_hms("2026-11-16", 13, 30, 0).timestamp(),
    });
    let before_pass_end = today(&with_pass, &at_hms("2026-11-16", 13, 29, 30), 0);
    assert_eq!(before_pass_end.closed, None);
    assert_eq!(before_pass_end.left, Some(1));
}

#[test]
fn more_time_adds_to_today_only() {
    let mut stored = with(limits(60, 60));
    stored.extra = Some(Extra {
        day: "2026-11-16".into(),
        minutes: 30,
        pass_until: 0,
    });
    let t = today(&stored, &at("2026-11-16", 18, 0), 70 * 60);
    assert_eq!(t.left, Some(20));
    assert_eq!(t.extra_minutes, 30);
    let next = today(&stored, &at("2026-11-17", 18, 0), 70 * 60);
    assert_eq!(next.extra_minutes, 0);
    assert!(next.closed.is_some());
}

#[test]
fn more_time_in_bedtime_opens_play_for_that_long() {
    let mut stored = with(Rules {
        bedtime: Some(Bedtime {
            from: 21 * 60,
            to: 7 * 60,
        }),
        ..Rules::default()
    });
    let now = at("2026-11-16", 21, 10);
    stored.extra = Some(Extra {
        day: "2026-11-16".into(),
        minutes: 15,
        pass_until: now.timestamp() + 15 * 60,
    });
    let t = today(&stored, &now, 0);
    assert!(t.closed.is_none());
    assert_eq!(t.left, Some(15));
    let later = today(&stored, &at("2026-11-16", 21, 30), 0);
    assert_eq!(later.closed.unwrap().reason, ClosedReason::Bedtime);
}

#[test]
fn more_time_given_before_bedtime_runs_past_its_start() {
    let mut stored = with(Rules {
        bedtime: Some(Bedtime {
            from: 21 * 60,
            to: 7 * 60,
        }),
        ..Rules::default()
    });
    let now = at("2026-11-16", 20, 30);
    stored.extra = Some(Extra {
        day: "2026-11-16".into(),
        minutes: 60,
        pass_until: now.timestamp() + 60 * 60,
    });
    assert_eq!(today(&stored, &now, 0).left, Some(60));
    // Without it bedtime still comes first.
    stored.extra = None;
    assert_eq!(today(&stored, &now, 0).left, Some(30));
}

#[test]
fn rules_out_of_bounds_are_refused() {
    let good = Rules {
        bedtime: Some(Bedtime {
            from: 1290,
            to: 420,
        }),
        ..limits(15, MAX_LIMIT)
    };
    assert!(good.check().is_ok());
    for bad in [
        limits(0, 60),
        limits(20, 60),
        limits(60, MAX_LIMIT + 15),
        Rules {
            bedtime: Some(Bedtime { from: 600, to: 600 }),
            ..Rules::default()
        },
        Rules {
            bedtime: Some(Bedtime { from: 1440, to: 60 }),
            ..Rules::default()
        },
        Rules {
            bedtime: Some(Bedtime { from: 61, to: 300 }),
            ..Rules::default()
        },
    ] {
        assert!(bad.check().is_err(), "{bad:?}");
    }
}

#[test]
fn a_saved_control_with_junk_is_not_read() {
    let stored = with(limits(60, 60));
    let bytes = serde_json::to_vec(&stored).unwrap();
    assert_eq!(parse(&bytes), Some(stored));
    assert_eq!(parse(b"{}"), Some(Stored::default()));
    assert_eq!(parse(b"{\"pin\":null,\"open\":true}"), None);
    assert_eq!(parse(b"{\"rules\":{\"weekdayMinutes\":7}}"), None);
    assert_eq!(parse(b"not json"), None);
    assert_eq!(parse(&[0xff; 64]), None);
}

fn control(stored: Stored) -> Parental {
    Parental {
        inner: Mutex::new(Inner {
            root: None,
            stored,
            unlocked: None,
            running: None,
            skew: 0,
            finished: None,
            counted: DayCounts::default(),
            wait_clock: None,
        }),
    }
}

#[test]
fn wrong_pins_wait_longer_and_longer() {
    let p = control(with(Rules::default()));
    let wrong = SecretString::new("0000");
    for left in (0..FREE_TRIES).rev() {
        let a = p.unlock(&wrong, None);
        assert!(!a.ok);
        assert_eq!(a.tries_left, left);
    }
    let first = p.lock().stored.failures.wait_until;
    assert!(first > chrono::Utc::now().timestamp() + 50);
    // During the wait even the right PIN is refused, and nothing is counted.
    let a = p.unlock(&SecretString::new("4826"), None);
    assert!(!a.ok);
    assert!(a.view.wait_until.is_some());
    // The next miss after the wait waits twice as long.
    p.lock().stored.failures.wait_until = 0;
    // The wait starts at the miss, somewhere within the slow PIN check: a busy runner
    // takes seconds over it (114 s left in a CI run), so bound it by both ends.
    let before = chrono::Utc::now().timestamp();
    let a = p.unlock(&wrong, None);
    let after = chrono::Utc::now().timestamp();
    assert_eq!(a.tries_left, 0);
    let second = p.lock().stored.failures.wait_until;
    assert!(
        (before + 120..=after + 120).contains(&second),
        "{} to {}: {second}",
        before + 120,
        after + 120
    );
    // The right one then opens and forgets the misses.
    p.lock().stored.failures.wait_until = 0;
    let a = p.unlock(&SecretString::new("4826"), None);
    assert!(a.ok);
    assert!(a.view.unlocked_until.is_some());
    assert_eq!(p.lock().stored.failures, Failures::default());
}

#[test]
fn rules_change_only_after_the_pin() {
    let p = control(with(Rules::default()));
    assert!(p.set_rules(limits(60, 60), None).is_err());
    assert!(p.unlock(&SecretString::new("4826"), None).ok);
    let view = p.set_rules(limits(60, 90), None).unwrap();
    assert_eq!(view.rules.weekend_minutes, Some(90));
    p.relock(None);
    assert!(p.set_rules(Rules::default(), None).is_err());
}

#[test]
fn players_files_follow_the_parent_only_while_a_pin_is_set() {
    let p = control(with(Rules {
        players_mods: PlayersMods::Pin,
        ..Rules::default()
    }));
    assert_eq!(p.players_mods(), PlayersMods::Pin);
    assert_eq!(control(Stored::default()).players_mods(), PlayersMods::All);
    // Rules without the choice read as allowed.
    let old: Rules = serde_json::from_value(serde_json::json!({
        "weekdayMinutes": null, "weekendMinutes": null, "bedtime": null, "safeChat": true,
    }))
    .unwrap();
    assert_eq!(old.players_mods, PlayersMods::All);
    assert!(
        serde_json::from_value::<Rules>(serde_json::json!({
            "weekdayMinutes": null, "weekendMinutes": null, "bedtime": null, "safeChat": true,
            "playersMods": "everyone",
        }))
        .is_err()
    );
}

#[test]
fn a_new_pin_needs_the_old_one_or_the_recovery_code() {
    let p = control(Stored::default());
    assert!(
        p.set_pin(&SecretString::new(""), &SecretString::new("12"))
            .is_err()
    );
    p.set_pin(&SecretString::new(""), &SecretString::new("4826"))
        .unwrap();
    assert!(p.view(None).on);
    assert!(p.view(None).rules.safe_chat);
    // Right after it the rules are open: a new PIN or turning off needs no proof.
    let code = p
        .set_pin(&SecretString::new(""), &SecretString::new("4826"))
        .unwrap();
    p.relock(None);
    // Then the old PIN or the code is needed.
    assert!(
        p.set_pin(&SecretString::new(""), &SecretString::new("1111"))
            .is_err()
    );
    assert!(!p.turn_off(&SecretString::new(""), None).ok);
    assert!(p.view(None).on);
    assert!(
        p.set_pin(&SecretString::new("9999"), &SecretString::new("1111"))
            .is_err()
    );
    let lower = code.expose().to_lowercase();
    p.set_pin(&SecretString::new(lower), &SecretString::new("1111"))
        .unwrap();
    assert!(p.unlock(&SecretString::new("1111"), None).ok);
    // The old code went with the old PIN.
    p.relock(None);
    assert!(
        p.set_pin(
            &SecretString::new(code.expose()),
            &SecretString::new("2222")
        )
        .is_err()
    );
    assert!(p.unlock(&SecretString::new("1111"), None).ok);
    assert!(p.turn_off(&SecretString::new(""), None).ok);
    assert!(!p.view(None).on);
}

#[test]
fn more_time_is_a_fixed_step_and_needs_the_pin() {
    let p = control(with(limits(60, 60)));
    assert!(p.more_time(&SecretString::new("4826"), 45, None).is_err());
    let a = p.more_time(&SecretString::new("0000"), 30, None).unwrap();
    assert!(!a.ok);
    assert_eq!(a.view.extra_minutes, 0);
    let a = p.more_time(&SecretString::new("4826"), 30, None).unwrap();
    assert!(a.ok);
    assert_eq!(a.view.extra_minutes, 30);
    let a = p.more_time(&SecretString::new("4826"), 15, None).unwrap();
    assert_eq!(a.view.extra_minutes, 45);
}

#[test]
fn a_moved_clock_counts_by_the_server() {
    let p = control(with(Rules::default()));
    let now = chrono::Utc::now().timestamp();
    p.server_time(now - 3600);
    // The control reads the clock itself, which may have passed a second since `now`.
    let skew = p.lock().skew;
    assert!((3600..=3601).contains(&skew), "skew {skew}");
    // A few minutes off is the network, not a moved clock.
    p.server_time(now - 120);
    assert_eq!(p.lock().skew, 0);
}

#[test]
fn a_moved_clock_still_shows_the_pin_open_and_the_wait_by_its_own_time() {
    let p = control(with(Rules::default()));
    let device = chrono::Utc::now();
    p.server_time(device.timestamp() - 3600);
    let answer = p.unlock(&SecretString::new("4826"), None);
    assert!(answer.ok);
    let open = answer.view.unlocked_until.unwrap();
    assert!(open > device + chrono::Duration::minutes(9), "{open}");
    for _ in 0..FREE_TRIES + 1 {
        p.unlock(&SecretString::new("0000"), None);
    }
    let wait = p.view(None).wait_until.unwrap();
    assert!(wait > device + chrono::Duration::seconds(30), "{wait}");
}

#[test]
fn a_server_date_is_read_with_care() {
    let mut headers = reqwest::header::HeaderMap::new();
    assert_eq!(http_date(&headers), None);
    headers.insert(
        reqwest::header::DATE,
        "Mon, 16 Nov 2026 20:00:00 GMT".parse().unwrap(),
    );
    assert_eq!(http_date(&headers), Some(1_794_859_200));
    for junk in [
        "yesterday",
        "Thu, 01 Jan 1970 00:00:00 GMT",
        "Mon, 16 Nov 2026 25:00:00 GMT",
    ] {
        headers.insert(reqwest::header::DATE, junk.parse().unwrap());
        assert_eq!(http_date(&headers), None, "{junk}");
    }
}

#[test]
fn a_moved_clock_does_not_end_a_wait() {
    let mut f = Failures {
        count: FREE_TRIES - 1,
        wait_until: 1_000 + 60,
        next_wait: 120,
        started: 1_000,
    };
    // Running: the steady clock counts, whatever the wall clock says.
    assert_eq!(wait_end(&mut f.clone(), 1_030, Some(30)), Some(1_060));
    assert_eq!(
        wait_end(&mut f.clone(), 99_999, Some(30)),
        Some(99_999 + 30)
    );
    assert_eq!(wait_end(&mut f.clone(), 1_030, Some(60)), None);
    // After a restart the wall clock counts.
    assert_eq!(wait_end(&mut f.clone(), 1_030, None), Some(1_060));
    assert_eq!(wait_end(&mut f.clone(), 1_060, None), None);
    // A clock moved back before the wait began starts it again from now.
    assert_eq!(wait_end(&mut f, 500, None), Some(560));
    assert_eq!((f.started, f.wait_until), (500, 560));
    // No wait, no end; a junk length is bounded.
    assert_eq!(wait_end(&mut Failures::default(), 1_000, None), None);
    let mut junk = Failures {
        wait_until: i64::MAX,
        started: 0,
        ..Failures::default()
    };
    assert_eq!(
        wait_end(&mut junk, 10, Some(0)),
        Some(10 + i64::from(LONGEST_WAIT))
    );
}

#[test]
fn time_on_the_account_s_other_devices_counts_toward_today() {
    let p = control(with(limits(60, 60)));
    let today = Parental::now(&p.lock()).date_naive();
    let alone = p.view(None).today_minutes;
    p.played_elsewhere(today, 45);
    assert_eq!(p.view(None).today_minutes, alone + 45);
    // An earlier day's minutes and a smaller count of today change nothing.
    p.played_elsewhere(today - Days::new(1), 500);
    assert_eq!(p.view(None).today_minutes, alone + 45);
    p.played_elsewhere(today, 0);
    assert_eq!(p.view(None).today_minutes, alone + 45);
    // A day holds no more than a day.
    p.played_elsewhere(today, 100_000);
    let view = p.view(None);
    assert_eq!(view.today_minutes, alone + 1440);
    assert_eq!(view.left_minutes, Some(0));
    assert!(view.closed.is_some());
    // A new day starts from nothing.
    p.lock().skew = -86_400;
    assert_eq!(p.view(None).today_minutes, 0);
    p.played_elsewhere(today + Days::new(1), 30);
    assert_eq!(p.view(None).today_minutes, 30);
}

#[test]
fn today_s_time_stays_counted_after_a_reset_or_in_another_data_folder() {
    let first = tempfile::tempdir().unwrap();
    let root = DataRoot::new(first.path().to_path_buf()).unwrap();
    let p = control(with(limits(60, 60)));
    p.lock().root = Some(root.clone());
    let now = Parental::now(&p.lock());
    let (from, to) = local_day(now.date_naive());
    let game = crate::play_history::Entry {
        instance_id: crate::storage::paths::InstanceId::generate(),
        started_at: now.timestamp() - 3000,
        seconds: 3000,
        new_worlds: 0,
        with_friends: false,
        advancements: 0,
        unplayed: false,
        clock_ahead: 0,
    };
    p.played(&game);
    crate::play_history::add(&root, game.clone(), now.timestamp());
    let mut expected =
        crate::play_history::played_between(std::slice::from_ref(&game), None, from, to) / 60;
    assert_eq!(p.view(None).today_minutes, expected);
    // Settings → Reset deletes the play history: today's minutes still count.
    std::fs::remove_file(root.play_history()).unwrap();
    p.lock().finished = None;
    assert_eq!(p.view(None).today_minutes, expected);
    // And a game after the reset adds to them.
    let after = crate::play_history::Entry {
        started_at: now.timestamp() - 1200,
        seconds: 1200,
        ..game.clone()
    };
    p.played(&after);
    crate::play_history::add(&root, after.clone(), now.timestamp());
    let both = crate::play_history::played_between(&[game.clone(), after], None, from, to);
    assert_eq!(p.view(None).today_minutes, both / 60);
    expected = both / 60;
    // Another data folder with no history of today, after a restart, counts them too.
    let second = tempfile::tempdir().unwrap();
    let other = DataRoot::new(second.path().to_path_buf()).unwrap();
    std::fs::write(
        other.parental(),
        serde_json::to_vec(&p.lock().stored).unwrap(),
    )
    .unwrap();
    let q = control(Stored::default());
    q.load(&other);
    assert_eq!(q.view(None).today_minutes, expected);
    // Junk in the count's file is not read.
    assert_eq!(
        DayCounts::parse(b"{\"day\":\"2026-11-21\",\"here\":999999,\"elsewhere\":0}"),
        DayCounts::default()
    );
    assert_eq!(DayCounts::parse(b"not json"), DayCounts::default());
    // A launcher before this one kept a single day.
    let one = DayCounts::parse(b"{\"day\":\"2026-11-21\",\"here\":60,\"elsewhere\":0}");
    assert_eq!(one.0.len(), 1);
    assert_eq!(one.0[0].here, 60);
}

#[test]
fn bedtime_pass_crossing_midnight_stays_active_past_00_00() {
    let mut stored = Stored {
        rules: Rules {
            weekday_minutes: Some(60),
            weekend_minutes: Some(60),
            bedtime: Some(Bedtime {
                from: 22 * 60,
                to: 7 * 60,
            }),
            safe_chat: false,
            players_mods: PlayersMods::All,
        },
        ..Stored::default()
    };
    // Parent grants +60 min at 23:45 on 2026-11-21 -> pass valid until 00:45 on 2026-11-22.
    let before_midnight = at("2026-11-21", 23, 45);
    let after_midnight = at("2026-11-22", 0, 15);
    stored.extra = Some(Extra {
        day: "2026-11-21".into(),
        minutes: 60,
        pass_until: before_midnight.timestamp() + 60 * 60,
    });
    let state = today(&stored, &after_midnight, 0);
    assert_eq!(state.closed, None, "pass should remain open after midnight");
    assert_eq!(state.left, Some(30));
    assert_eq!(
        state.extra_minutes, 0,
        "yesterday's extra daily minutes do not carry into the new day"
    );
    // Once pass_until expires at 00:45, bedtime closes again.
    let expired = at("2026-11-22", 0, 45);
    let closed_state = today(&stored, &expired, 0);
    assert_eq!(
        closed_state.closed.as_ref().map(|c| c.reason),
        Some(ClosedReason::Bedtime)
    );
}

#[test]
fn bedtime_uses_wall_clock_hour_and_minute_on_dst_days() {
    fn utc_dt(y: i32, m: u32, d: u32, h: u32, min: u32) -> chrono::NaiveDateTime {
        NaiveDate::from_ymd_opt(y, m, d)
            .unwrap()
            .and_hms_opt(h, min, 0)
            .unwrap()
    }
    #[derive(Clone, Copy)]
    struct DstShift {
        shift_after_utc: i64,
        before_offset: i32,
        after_offset: i32,
    }
    impl TimeZone for DstShift {
        type Offset = chrono::FixedOffset;
        fn from_offset(offset: &Self::Offset) -> Self {
            Self {
                shift_after_utc: 0,
                before_offset: offset.local_minus_utc(),
                after_offset: offset.local_minus_utc(),
            }
        }
        fn offset_from_local_date(
            &self,
            local: &NaiveDate,
        ) -> chrono::MappedLocalTime<Self::Offset> {
            self.offset_from_local_datetime(&local.and_hms_opt(0, 0, 0).unwrap())
        }
        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> chrono::MappedLocalTime<Self::Offset> {
            let approx = local.and_utc().timestamp() - i64::from(self.before_offset);
            let off = if approx >= self.shift_after_utc {
                self.after_offset
            } else {
                self.before_offset
            };
            chrono::MappedLocalTime::Single(chrono::FixedOffset::east_opt(off).unwrap())
        }
        fn offset_from_utc_date(&self, utc: &NaiveDate) -> Self::Offset {
            self.offset_from_utc_datetime(&utc.and_hms_opt(0, 0, 0).unwrap())
        }
        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> Self::Offset {
            let off = if utc.and_utc().timestamp() >= self.shift_after_utc {
                self.after_offset
            } else {
                self.before_offset
            };
            chrono::FixedOffset::east_opt(off).unwrap()
        }
    }

    let stored = Stored {
        rules: Rules {
            weekday_minutes: None,
            weekend_minutes: None,
            bedtime: Some(Bedtime {
                from: 22 * 60,
                to: 7 * 60,
            }),
            safe_chat: false,
            players_mods: PlayersMods::All,
        },
        ..Stored::default()
    };

    // Fall-back day (UTC+2 -> UTC+1 at 01:00 UTC): 25h local day. At 21:00 local (+01), still 1h before 22:00 bedtime.
    let fall_back = DstShift {
        shift_after_utc: utc_dt(2026, 10, 25, 1, 0).and_utc().timestamp(),
        before_offset: 7200,
        after_offset: 3600,
    };
    let nine_pm = fall_back.from_utc_datetime(&utc_dt(2026, 10, 25, 20, 0));
    assert_eq!(nine_pm.hour(), 21);
    let fall_state = today(&stored, &nine_pm, 0);
    assert_eq!(fall_state.closed, None);
    assert_eq!(fall_state.left, Some(60));

    // Spring-forward day (UTC+1 -> UTC+2 at 01:00 UTC): 23h local day. At 22:30 local (+02), already inside bedtime.
    let spring_forward = DstShift {
        shift_after_utc: utc_dt(2026, 3, 29, 1, 0).and_utc().timestamp(),
        before_offset: 3600,
        after_offset: 7200,
    };
    let ten_thirty = spring_forward.from_utc_datetime(&utc_dt(2026, 3, 29, 20, 30));
    assert_eq!((ten_thirty.hour(), ten_thirty.minute()), (22, 30));
    let spring_state = today(&stored, &ten_thirty, 0);
    assert_eq!(
        spring_state.closed.as_ref().map(|c| c.reason),
        Some(ClosedReason::Bedtime)
    );
}

#[cfg(unix)]
#[test]
fn the_game_s_clock_file_never_follows_a_link_the_game_left() {
    let dir = tempfile::tempdir().unwrap();
    let run = dir.path().join("run");
    std::fs::create_dir_all(&run).unwrap();
    let victim = dir.path().join("victim.txt");
    std::fs::write(&victim, "keep").unwrap();
    let file = run.join("parental");
    let view = |left: u64| ParentalView {
        on: true,
        unlocked_until: None,
        wait_until: None,
        rules: Rules::default(),
        today_minutes: 0,
        extra_minutes: 0,
        left_minutes: Some(left),
        closed: None,
    };
    game::start(file.clone(), &view(30)).unwrap();
    // A sandboxed game may write its run folder: links at the old fixed
    // temporary name and at the file itself.
    std::os::unix::fs::symlink(&victim, run.join("parental.part")).unwrap();
    game::follow(&view(45));
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
    let meta = std::fs::symlink_metadata(&file).unwrap();
    assert!(meta.file_type().is_file());
    let text = std::fs::read_to_string(&file).unwrap();
    assert!(text.starts_with("{\"endsAt\":"), "{text}");
    std::fs::remove_file(&file).unwrap();
    std::os::unix::fs::symlink(&victim, &file).unwrap();
    game::follow(&view(5));
    assert_eq!(std::fs::read_to_string(&victim).unwrap(), "keep");
    assert!(
        std::fs::symlink_metadata(&file)
            .unwrap()
            .file_type()
            .is_file()
    );
}

#[test]
fn a_day_whose_midnight_daylight_saving_skips_starts_when_the_clock_goes_on() {
    /// UTC-4 until the clock jumps from 00:00 to 01:00 on 2026-09-06, UTC-3 after.
    #[derive(Clone, Copy)]
    struct Skip;
    const SHIFT: i64 = 1_788_667_200; // 2026-09-06 04:00 UTC
    fn offset(after: bool) -> FixedOffset {
        FixedOffset::west_opt(if after { 3 * 3600 } else { 4 * 3600 }).unwrap()
    }
    impl TimeZone for Skip {
        type Offset = FixedOffset;
        fn from_offset(_: &Self::Offset) -> Self {
            Skip
        }
        fn offset_from_local_date(
            &self,
            local: &NaiveDate,
        ) -> chrono::MappedLocalTime<FixedOffset> {
            self.offset_from_local_datetime(&local.and_time(NaiveTime::MIN))
        }
        fn offset_from_local_datetime(
            &self,
            local: &chrono::NaiveDateTime,
        ) -> chrono::MappedLocalTime<FixedOffset> {
            let as_before = local.and_utc().timestamp() + 4 * 3600;
            if as_before < SHIFT {
                chrono::MappedLocalTime::Single(offset(false))
            } else if as_before < SHIFT + 3600 {
                chrono::MappedLocalTime::None
            } else {
                chrono::MappedLocalTime::Single(offset(true))
            }
        }
        fn offset_from_utc_date(&self, utc: &NaiveDate) -> FixedOffset {
            self.offset_from_utc_datetime(&utc.and_time(NaiveTime::MIN))
        }
        fn offset_from_utc_datetime(&self, utc: &chrono::NaiveDateTime) -> FixedOffset {
            offset(utc.and_utc().timestamp() >= SHIFT)
        }
    }
    let day: NaiveDate = "2026-09-06".parse().unwrap();
    let (from, to) = day_bounds(&Skip, day);
    assert_eq!(from, SHIFT, "the day starts at 01:00 local");
    assert_eq!(to - from, 23 * 3600);
    assert_eq!(day_bounds(&Skip, day.pred_opt().unwrap()).1, SHIFT);
    // A bedtime at 00:30 that day begins when the clock goes on.
    assert_eq!(at_minute(&Skip, day, 30), SHIFT);
}

#[test]
fn a_game_whose_end_the_launcher_never_saw_still_counts_once() {
    let p = control(with(limits(60, 60)));
    let now = Parental::now(&p.lock());
    let start = now.timestamp() - 600;
    let (from, to) = local_day(now.date_naive());
    let minutes = crate::play_history::overlap(start, now.timestamp(), from, to) / 60;
    p.still_open(start);
    // While it runs it counts as the open game, not twice.
    assert_eq!(p.view(Some(start)).today_minutes, minutes);
    // The launcher ended before it: the minutes the clock saw still count.
    assert_eq!(p.view(None).today_minutes, minutes);
    // Its end seen after all: counted once.
    let game = crate::play_history::Entry {
        instance_id: crate::storage::paths::InstanceId::generate(),
        started_at: start + 5,
        seconds: 595,
        new_worlds: 0,
        with_friends: false,
        advancements: 0,
        unplayed: false,
        clock_ahead: 0,
    };
    p.played(&game);
    let counted = p.view(None).today_minutes;
    assert!(
        counted == minutes || counted + 1 == minutes,
        "{counted} {minutes}"
    );
    // A next game folds one never seen to end into the day.
    p.still_open(now.timestamp() - 300);
    p.still_open(now.timestamp() - 60);
    assert!(p.view(Some(now.timestamp() - 60)).today_minutes >= counted + 4);
}

#[test]
fn own_java_saved_before_the_pin_waits_for_the_parent() {
    let id = "0f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0";
    let java = std::path::Path::new("/opt/java/bin/java");
    // No control: nothing waits.
    let off = control(Stored::default());
    assert!(!off.java_waits(id, "-Xss4M", None));
    let p = control(with(Rules::default()));
    // Options from before the PIN, or saved without it, wait.
    assert!(p.java_waits(id, "-Xss4M", None));
    assert!(p.java_waits(id, "", Some(java)));
    assert!(!p.java_waits(id, "  ", None), "none of its own");
    p.saved_java(id, "-Xss4M", Some(java));
    assert!(p.java_waits(id, "-Xss4M", Some(java)));
    // Saved with the PIN given lately: theirs, as saved.
    assert!(p.unlock(&SecretString::new("4826"), None).ok);
    p.saved_java(id, "-Xss4M", Some(java));
    assert!(!p.java_waits(id, "-Xss4M", Some(java)));
    assert!(p.java_waits(id, "-Xss8M", Some(java)), "changed since");
    assert!(p.java_waits(id, "-Xss4M", None), "another Java");
    assert!(p.java_waits("1f1e2d3c-4b5a-4978-8796-a5b4c3d2e1f0", "-Xss4M", Some(java)));
}

/// The device's clock an hour or a day off counts a game by how long it ran.
#[test]
fn a_moved_clock_neither_hides_a_game_nor_makes_it_longer() {
    for ahead in [7200, 86_400 * 2, -7200, -86_400 * 2] {
        let dir = tempfile::tempdir().unwrap();
        let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
        let p = control(with(limits(60, 60)));
        p.lock().root = Some(root.clone());
        let device = chrono::Utc::now().timestamp();
        p.server_time(device - ahead);
        let now = Parental::now(&p.lock()).timestamp();
        let (from, to) = local_day(Parental::now(&p.lock()).date_naive());
        let real = crate::play_history::overlap(now - 1800, now, from, to) / 60;
        let run = device - 1800;
        p.still_open(run);
        assert_eq!(p.view(Some(run)).today_minutes, real, "{ahead}");
        assert_eq!(p.view(None).today_minutes, real, "{ahead}");
        let game = crate::play_history::Entry {
            instance_id: crate::storage::paths::InstanceId::generate(),
            started_at: run,
            seconds: 1800,
            new_worlds: 0,
            with_friends: false,
            advancements: 0,
            unplayed: false,
            clock_ahead: p.clock_ahead(),
        };
        p.played(&game);
        assert_eq!(p.view(None).today_minutes, real, "{ahead}");
        // Its run is still shown for a moment: counted, it does not count again.
        p.still_open(run);
        assert_eq!(p.view(Some(run)).today_minutes, real, "{ahead}");
        assert_eq!(p.view(None).today_minutes, real, "{ahead}");
        // From the history alone, as after the control is turned on later that day.
        crate::play_history::add(&root, game, device);
        p.lock().counted = DayCounts::default();
        p.lock().finished = None;
        assert_eq!(p.view(None).today_minutes, real, "{ahead}");
    }
}

/// The server's time heard only while the game runs.
#[test]
fn a_clock_found_wrong_during_a_game_leaves_its_time_as_it_is() {
    for ahead in [7200, -7200] {
        let p = control(with(limits(60, 60)));
        let device = chrono::Utc::now().timestamp();
        let run = device - 600;
        p.still_open(run);
        p.server_time(device - ahead);
        let now = Parental::now(&p.lock());
        let (from, to) = local_day(now.date_naive());
        let real = crate::play_history::overlap(now.timestamp() - 600, now.timestamp(), from, to);
        p.still_open(run);
        assert_eq!(p.view(Some(run)).today_minutes, real / 60, "{ahead}");
        assert_eq!(p.view(None).today_minutes, real / 60, "{ahead}");
    }
}

/// The launcher closed while the game ran, and the clock moved back before it opened again.
#[test]
fn a_game_seen_by_an_earlier_launcher_keeps_its_time() {
    let p = control(with(limits(60, 60)));
    let now = Parental::now(&p.lock());
    let (from, to) = local_day(now.date_naive());
    // Ninety minutes back after thirty played: the run began an hour from now.
    let run = now.timestamp() + 3600;
    p.lock().counted.set(Counted {
        day: now.date_naive(),
        here: 0,
        elsewhere: 0,
        open: Some(Open {
            start: run,
            seen: run + 1800,
            run,
        }),
    });
    assert_eq!(p.ran(run), 1800);
    assert_eq!(p.ran(run + 1), 0);
    p.still_open(run);
    let real = crate::play_history::overlap(now.timestamp() - 1800, now.timestamp(), from, to);
    assert_eq!(p.view(Some(run)).today_minutes, real / 60);
}

#[test]
fn a_clock_moved_back_does_not_keep_the_rules_open() {
    let p = control(with(Rules::default()));
    assert!(p.unlock(&SecretString::new("4826"), None).ok);
    assert!(p.unlocked());
    // An hour back: ten minutes stay the most there is.
    let (at, steady) = p.lock().unlocked.unwrap();
    p.lock().unlocked = Some((at + 3600, steady));
    let until = p.view(None).unlocked_until.unwrap();
    assert!(until <= chrono::Utc::now() + chrono::Duration::seconds(UNLOCKED_SECONDS));
    // Ten minutes by the steady clock close them, whatever the device's shows.
    let long_ago = steady.checked_sub(std::time::Duration::from_secs(601));
    if let Some(long_ago) = long_ago {
        p.lock().unlocked = Some((at + 3600, long_ago));
        assert!(!p.unlocked());
    }
    // And so do ten minutes by the device's: the steady one stands still in sleep.
    p.lock().unlocked = Some((at - 601, steady));
    assert!(!p.unlocked());
}

/// Without the internet a clock moved to other days and back finds today's count.
#[test]
fn another_day_on_the_clock_keeps_the_count_of_today() {
    let dir = tempfile::tempdir().unwrap();
    let root = DataRoot::new(dir.path().to_path_buf()).unwrap();
    let p = control(with(limits(60, 60)));
    p.lock().root = Some(root.clone());
    let today = Parental::now(&p.lock()).date_naive();
    Parental::count(&mut p.lock(), today, 1800, 0);
    // The clock is what the server's time would say, moved by days.
    for days in [1, 2, 1, -1] {
        p.lock().skew = -86_400 * days;
        p.lock().finished = None;
        assert_eq!(p.view(None).today_minutes, 0, "{days}");
        p.lock().finished = None;
        let day = Parental::now(&p.lock()).date_naive();
        Parental::count(&mut p.lock(), day, 60, 0);
        assert_eq!(p.view(None).today_minutes, 1, "{days}");
        p.lock().counted.set(Counted {
            day,
            here: 0,
            elsewhere: 0,
            open: None,
        });
    }
    p.lock().skew = 0;
    p.lock().finished = None;
    assert_eq!(p.view(None).today_minutes, 30);
    // And after a restart, from the file and the vault.
    Parental::count(&mut p.lock(), today + chrono::Days::new(1), 60, 0);
    std::fs::write(
        root.parental(),
        serde_json::to_vec(&p.lock().stored).unwrap(),
    )
    .unwrap();
    let q = control(Stored::default());
    q.load(&root);
    assert_eq!(q.view(None).today_minutes, 30);
    assert_eq!(q.lock().counted.0.len(), 2);
}

#[test]
fn the_counts_kept_are_few_and_hold_the_day_counted_now() {
    let first: NaiveDate = "2026-12-01".parse().unwrap();
    let count = |day: u64| Counted {
        day: first + chrono::Days::new(day),
        here: 60,
        elsewhere: 0,
        open: None,
    };
    let mut days = DayCounts::default();
    for day in 10..20 {
        days.raise(count(day));
    }
    assert_eq!(days.0.len(), DAYS_KEPT);
    assert_eq!(days.on(count(19).day), Some(count(19)));
    // A clock moved back: that day counts, though it is the oldest.
    days.raise(count(0));
    assert_eq!(days.0.len(), DAYS_KEPT);
    assert_eq!(days.on(count(0).day), Some(count(0)));
    // As long as the system's vault takes.
    let open = Open {
        start: i64::MAX,
        seen: i64::MAX,
        run: i64::MAX,
    };
    for day in 0..20 {
        days.set(Counted {
            here: DAY_SECONDS,
            elsewhere: DAY_SECONDS,
            open: Some(open),
            ..count(day)
        });
    }
    assert!(serde_json::to_string(&days).unwrap().len() < 1000);
}

/// The time play opens again is shown by the device's own clock, as the other times are.
#[test]
fn a_wrong_clock_shows_its_own_time_for_when_play_opens() {
    let p = control(with(limits(0, 0)));
    let right = p.view(None).closed.map(|c| c.until);
    p.lock().skew = 7200;
    let now = Parental::now(&p.lock());
    let shown = p.view(None).closed.map(|c| c.until);
    let inner = p.lock();
    let by_server = today(&inner.stored, &now, 0).closed.map(|c| c.until);
    assert_eq!(
        shown,
        by_server.map(|u| u + chrono::Duration::seconds(7200))
    );
    assert_eq!(shown.is_some(), right.is_some());
    assert!(shown.is_some());
}
