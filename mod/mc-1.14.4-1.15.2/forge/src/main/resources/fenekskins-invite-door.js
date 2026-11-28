// The invite door on Forge 1.14.2 to 1.16.4, which has no Mixin: what the Mixin of the
// newer versions hooks, rewritten in here. Each rewrite only adds calls before a return or
// after a call, never a branch, so the stack map frames stay valid. Methods are named by SRG
// name, which the game runs with. The three classes whose rewrite guards a guest (sign-in,
// "published", operator rights) mark it in their static initializer once it is in, and
// DoorHooks opens the door only with all three marked: a release where one is missing keeps
// the door shut.
var ASMAPI = Java.type('net.minecraftforge.coremod.api.ASMAPI');
var Opcodes = Java.type('org.objectweb.asm.Opcodes');
var InsnList = Java.type('org.objectweb.asm.tree.InsnList');
var InsnNode = Java.type('org.objectweb.asm.tree.InsnNode');
var LdcInsnNode = Java.type('org.objectweb.asm.tree.LdcInsnNode');
var MethodInsnNode = Java.type('org.objectweb.asm.tree.MethodInsnNode');
var MethodNode = Java.type('org.objectweb.asm.tree.MethodNode');
var VarInsnNode = Java.type('org.objectweb.asm.tree.VarInsnNode');

var DOOR = 'to/fenek/skins/forge/DoorHooks';
var INVITE = 'to/fenek/skins/invite/Invite';
var OBJECT = 'Ljava/lang/Object;';
var PROFILE = 'Lcom/mojang/authlib/GameProfile;';

function method(node, srg, desc) {
  var name = ASMAPI.mapMethod(srg);
  for (var m = 0; m < node.methods.size(); m++) {
    var found = node.methods.get(m);
    if (found.name === name && (desc === null || found.desc === desc)) {
      return found;
    }
  }
  return null;
}

// Before every return of this opcode: the loads, then the hook, which takes the value
// returned and gives back the one to return. Answers how many returns it rewrote.
function beforeReturns(target, opcode, loads, hook, desc) {
  var count = 0;
  var insns = target.instructions.toArray();
  for (var i = 0; i < insns.length; i++) {
    if (insns[i].getOpcode() === opcode) {
      var call = new InsnList();
      for (var l = 0; l < loads.length; l++) {
        call.add(new VarInsnNode(Opcodes.ALOAD, loads[l]));
      }
      call.add(new MethodInsnNode(Opcodes.INVOKESTATIC, DOOR, hook, desc, false));
      target.instructions.insertBefore(insns[i], call);
      count++;
    }
  }
  target.maxStack += loads.length;
  return count;
}

// Invite.hook(kind) first thing in the class's static initializer, made if it has none.
function mark(node, kind) {
  var init = null;
  for (var m = 0; m < node.methods.size(); m++) {
    if (node.methods.get(m).name === '<clinit>') {
      init = node.methods.get(m);
    }
  }
  if (init === null) {
    init = new MethodNode(Opcodes.ACC_STATIC, '<clinit>', '()V', null, null);
    init.instructions.add(new InsnNode(Opcodes.RETURN));
    node.methods.add(init);
  }
  var call = new InsnList();
  call.add(new LdcInsnNode(kind));
  call.add(
    new MethodInsnNode(Opcodes.INVOKESTATIC, INVITE, 'hook', '(Ljava/lang/String;)V', false)
  );
  init.instructions.insert(call);
  init.maxStack = Math.max(init.maxStack, 1);
}

function initializeCoreMod() {
  return {
    fenekskins_invite_local: {
      target: { type: 'CLASS', name: 'net.minecraft.network.NetworkSystem' },
      transformer: function (node) {
        // addLocalEndpoint: where the door's loop starts.
        var target = method(node, 'func_151270_a', '()Ljava/net/SocketAddress;');
        if (target !== null) {
          beforeReturns(
            target,
            Opcodes.ARETURN,
            [0],
            'local',
            '(Ljava/net/SocketAddress;' + OBJECT + ')Ljava/net/SocketAddress;'
          );
        }
        return node;
      },
    },
    fenekskins_invite_auth: {
      target: { type: 'CLASS', name: 'net.minecraft.network.login.ServerLoginNetHandler' },
      transformer: function (node) {
        // processLoginStart: its one isServerInOnlineMode call goes through DoorHooks.auth.
        var target = method(node, 'func_147316_a', null);
        var online = ASMAPI.mapMethod('func_71266_T');
        var calls = [];
        if (target !== null) {
          var insns = target.instructions.toArray();
          for (var i = 0; i < insns.length; i++) {
            var insn = insns[i];
            if (
              insn.getOpcode() === Opcodes.INVOKEVIRTUAL &&
              insn.name === online &&
              insn.desc === '()Z'
            ) {
              calls.push(insn);
            }
          }
        }
        if (calls.length === 1) {
          var call = new InsnList();
          call.add(new VarInsnNode(Opcodes.ALOAD, 0));
          call.add(
            new MethodInsnNode(Opcodes.INVOKESTATIC, DOOR, 'auth', '(Z' + OBJECT + ')Z', false)
          );
          target.instructions.insert(calls[0], call);
          target.maxStack += 1;
          mark(node, 'auth');
        }
        return node;
      },
    },
    fenekskins_invite_published: {
      target: { type: 'CLASS', name: 'net.minecraft.server.integrated.IntegratedServer' },
      transformer: function (node) {
        // getPublic
        var target = method(node, 'func_71344_c', '()Z');
        if (
          target !== null &&
          beforeReturns(target, Opcodes.IRETURN, [0], 'published', '(Z' + OBJECT + ')Z') > 0
        ) {
          mark(node, 'published');
        }
        return node;
      },
    },
    fenekskins_invite_op: {
      target: { type: 'CLASS', name: 'net.minecraft.server.management.PlayerList' },
      transformer: function (node) {
        // canSendCommands(GameProfile)
        var target = method(node, 'func_152596_g', '(' + PROFILE + ')Z');
        if (
          target !== null &&
          beforeReturns(target, Opcodes.IRETURN, [0, 1], 'op', '(Z' + OBJECT + PROFILE + ')Z') > 0
        ) {
          mark(node, 'op');
        }
        return node;
      },
    },
  };
}
