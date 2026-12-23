// "Invite friends" in the pause menu and on the "Open to LAN" screen of Forge 1.14.2 to 1.16.4:
// each screen's init() ends in a DoorHooks call, which adds the button. Only a call before each
// return, never a branch; a class without that method is left as it is.
var ASMAPI = Java.type('net.minecraftforge.coremod.api.ASMAPI');
var Opcodes = Java.type('org.objectweb.asm.Opcodes');
var InsnList = Java.type('org.objectweb.asm.tree.InsnList');
var MethodInsnNode = Java.type('org.objectweb.asm.tree.MethodInsnNode');
var VarInsnNode = Java.type('org.objectweb.asm.tree.VarInsnNode');

function ending(hook) {
  return function (node) {
    // init(): by its own name before 1.16, by an SRG one from it.
    var name = ASMAPI.mapMethod('func_231160_c_');
    for (var m = 0; m < node.methods.size(); m++) {
      var target = node.methods.get(m);
      if ((target.name !== 'init' && target.name !== name) || target.desc !== '()V') {
        continue;
      }
      var insns = target.instructions.toArray();
      for (var i = 0; i < insns.length; i++) {
        if (insns[i].getOpcode() === Opcodes.RETURN) {
          var call = new InsnList();
          call.add(new VarInsnNode(Opcodes.ALOAD, 0));
          call.add(
            new MethodInsnNode(
              Opcodes.INVOKESTATIC,
              'to/fenek/skins/forge/DoorHooks',
              hook,
              '(Ljava/lang/Object;)V',
              false
            )
          );
          target.instructions.insertBefore(insns[i], call);
        }
      }
      target.maxStack = Math.max(target.maxStack, 1);
      break;
    }
    return node;
  };
}

function initializeCoreMod() {
  return {
    fenekskins_menu_pause: {
      target: { type: 'CLASS', name: 'net.minecraft.client.gui.screen.IngameMenuScreen' },
      transformer: ending('pauseMenu'),
    },
    fenekskins_menu_lan: {
      target: { type: 'CLASS', name: 'net.minecraft.client.gui.screen.ShareToLanScreen' },
      transformer: ending('lanMenu'),
    },
  };
}
