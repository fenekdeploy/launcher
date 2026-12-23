package com.mojang.authlib;

/** Stands in for the game's library: a login before 1.20.2 keeps its nick in one of these. */
public final class GameProfile {
    private final String name;

    public GameProfile(String name) {
        this.name = name;
    }

    public String getName() {
        return name;
    }
}
