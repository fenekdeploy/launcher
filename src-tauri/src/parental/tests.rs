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
            unlocked_until: None,
            skew: 0,
            finished: None,
            counted: None,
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
    p.played_elsewhere(today + Days::new(1), 30);
    assert_eq!(p.view(None).today_minutes, alone);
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
    };
    crate::play_history::add(&root, game.clone(), now.timestamp());
    let expected = crate::play_history::played_between(&[game], None, from, to) / 60;
    p.played();
    assert_eq!(p.view(None).today_minutes, expected);
    // Settings → Reset deletes the play history: today's minutes still count.
    std::fs::remove_file(root.play_history()).unwrap();
    p.played();
    assert_eq!(p.view(None).today_minutes, expected);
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
        Counted::parse(b"{\"day\":\"2026-11-21\",\"here\":999999,\"elsewhere\":0}"),
        None
    );
    assert_eq!(Counted::parse(b"not json"), None);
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
