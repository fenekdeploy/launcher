package to.fenek.skins.mixin;

import to.fenek.skins.game.SafeLine;
import to.fenek.skins.game.ShotLine;
import to.fenek.skins.shot.Shots;
import net.minecraft.client.gui.components.ChatComponent;
import net.minecraft.network.chat.Component;
import org.spongepowered.asm.mixin.Mixin;
import org.spongepowered.asm.mixin.Shadow;
import org.spongepowered.asm.mixin.injection.At;
import org.spongepowered.asm.mixin.injection.ModifyVariable;

/**
 * The screenshot line gets [Copy] and [To a friend] on its way into the chat, in 26.x, where
 * the game adds its own lines through addClientSystemMessage. In fenekskins.guests.mixins.json,
 * which only 26.x's jars name; not remapped, as 26.x has no obfuscated names and 1.21.11, which
 * compiles this code too, has no such method.
 */
@Mixin(value = ChatComponent.class, remap = false)
abstract class ChatComponentClientMixin {
    @Shadow
    public abstract void addClientSystemMessage(Component message);

    @ModifyVariable(method = "addClientSystemMessage", at = @At("HEAD"), argsOnly = true)
    private Component fenekskins$shot(Component message) {
        Shots.hooked();
        return ShotLine.line(message, this::addClientSystemMessage);
    }

    /** The safe chat: the server's lines. Not required, as names change in snapshots. */
    @ModifyVariable(method = "addServerSystemMessage", at = @At("HEAD"), argsOnly = true, require = 0)
    private Component fenekskins$safeServer(Component message) {
        return SafeLine.filter(message, false);
    }

    /** The safe chat: the players' lines. */
    @ModifyVariable(method = "addPlayerMessage", at = @At("HEAD"), argsOnly = true, require = 0)
    private Component fenekskins$safePlayer(Component message) {
        return SafeLine.filter(message, true);
    }
}
