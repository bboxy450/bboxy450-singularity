// Copyright 2026 Boxy (bboxy450) and contributors.
// SPDX-License-Identifier: LicenseRef-bboxy450-Software-License-1.0-Draft
// Project: bboxy450-singularity — https://github.com/bboxy450/bboxy450-singularity
// Keep accurate reuse credit. Policy: https://github.com/bboxy450/bboxy450-singularity/blob/main/ATTRIBUTION.md
// Private Chrome transport for feed video. Same stdin/stdout and frame tickets
// as browser_host.rs. Chrome's pipe is local, with no listening socket.
#import <Foundation/Foundation.h>
#import <ImageIO/ImageIO.h>
#import <IOSurface/IOSurface.h>
#import <servers/bootstrap.h>
#include <poll.h>
#include <spawn.h>
#include <sys/wait.h>
#include <unistd.h>
#include <crt_externs.h>

static int input;
@interface Tab : NSObject {
@public
    NSString *tag, *session, *target, *ticket;
    int pending, historyID, step, startingCast;
    mach_port_t port;
    BOOL closed;
}
@end
@implementation Tab
- (void)dealloc { if (port) mach_port_deallocate(mach_task_self(),port); }
@end
static int serial;
static NSMutableDictionary<NSString *, Tab *> *tabs;
// The poll loop dispatches one complete message at a time.
static Tab *tab;
static BOOL sendJSON(int fd, NSDictionary *value) {
    NSData *bytes = [NSJSONSerialization dataWithJSONObject:value options:0 error:nil];
    if (!bytes) return NO;
    if (fd==1 && write(fd,tab->tag.UTF8String,27)!=27) return NO;
    const char *p = bytes.bytes;
    for (size_t left = bytes.length; left;) {
        ssize_t n = write(fd, p, left);
        if (n <= 0) return NO;
        p += n;
        left -= n;
    }
    return write(fd, fd == STDOUT_FILENO ? "\n" : "\0", 1) == 1;
}

static void call(NSString *method, NSDictionary *params) {
    NSMutableDictionary *cmd = [@{@"id":@(--serial), @"method":method, @"params":params} mutableCopy];
    if (tab->session) cmd[@"sessionId"] = tab->session;
    if (!sendJSON(input,cmd)) exit(1);
}

static void pane(NSDictionary *event);
static void frame(NSDictionary *params);

static void closeTab(void) {
    tab->closed=YES;
    if (!tab->session) return;
    sendJSON(input,@{@"id":@(--serial),@"method":@"Target.closeTarget",@"params":@{@"targetId":tab->target}});
    [tabs removeObjectForKey:tab->tag];
    tab=nil;
}

static void receive(NSDictionary *msg) {
    NSString *method = msg[@"method"];
    NSDictionary *params = msg[@"params"];
    int ident = [msg[@"id"] intValue];
    if (!tab->session) {
        if (!tab->target) {
            tab->target = msg[@"result"][@"targetId"];
            if (!tab->target) exit(1);
            call(@"Target.attachToTarget",@{@"targetId":tab->target,@"flatten":@YES});
            tab->pending=serial;
            return;
        }
        tab->session=msg[@"result"][@"sessionId"];
        if (!tab->session) exit(1);
        if (tab->closed) { closeTab(); return; }
        call(@"Page.enable",@{});
        call(@"Page.setDownloadBehavior",@{@"behavior":@"deny"});
        sendJSON(1,@{@"method":@"BBoxy.browserReady"});
        return;
    }
    if ([method isEqual:@"Page.screencastFrame"]) {
        if (!tab->startingCast) frame(params);
        call(@"Page.screencastFrameAck",@{@"sessionId":params[@"sessionId"]});
        return;
    }
    if (ident < 0 && ident == tab->startingCast) tab->startingCast=0;
    if (ident < 0 && ident == tab->historyID) {
        NSArray *entries=msg[@"result"][@"entries"];
        NSInteger i=[msg[@"result"][@"currentIndex"] integerValue]+tab->step;
        if (i>=0 && i<(NSInteger)entries.count)
            call(@"Page.navigateToHistoryEntry",@{@"entryId":entries[i][@"id"]});
    }
    if (ident < 0) return;
    if ([method isEqual:@"Page.javascriptDialogOpening"])
        call(@"Page.handleJavaScriptDialog",@{@"accept":@NO});
    if ([method isEqual:@"Page.frameNavigated"] && !params[@"frame"][@"parentId"])
        sendJSON(1,@{@"method":@"BBoxy.address",@"params":@{@"url":params[@"frame"][@"url"]}});
    NSMutableDictionary *reply = [msg mutableCopy];
    [reply removeObjectForKey:@"sessionId"];
    if (!sendJSON(1,reply)) exit(1);
}

static void dispatchLine(NSData *line, BOOL chrome) {
    if (!chrome) {
        if (line.length<27) exit(1);
        NSString *key=[[NSString alloc] initWithBytes:line.bytes length:27 encoding:NSASCIIStringEncoding];
        line=[line subdataWithRange:NSMakeRange(27,line.length-27)];
        tab=tabs[key];
        if ([line isEqual:[@"open" dataUsingEncoding:NSASCIIStringEncoding]]) {
            tab=[Tab new];
            tab->tag=key;
            tabs[key]=tab;
            call(@"Target.createTarget",@{@"url":@"about:blank",@"background":@YES,@"focus":@NO,@"newWindow":@YES,@"windowState":@"minimized"});
            tab->pending=serial;
            return;
        }
        if (!tab) return;
        if ([line isEqual:[@"close" dataUsingEncoding:NSASCIIStringEncoding]]) {
            closeTab();
            return;
        }
    }
    NSDictionary *msg = [NSJSONSerialization JSONObjectWithData:line options:0 error:nil];
    if (![msg isKindOfClass:NSDictionary.class]) exit(1);
    if (chrome) {
        for (Tab *candidate in tabs.allValues) {
            if (candidate->session ? [candidate->session isEqual:msg[@"sessionId"]] :
                candidate->pending==[msg[@"id"] intValue]) {
                tab=candidate;
                receive(msg);
                return;
            }
        }
    } else if (msg[@"pane"]) pane(msg[@"pane"]);
    else {
        NSMutableDictionary *request = [msg mutableCopy];
        request[@"sessionId"] = tab->session;
        if (!sendJSON(input,request)) exit(1);
    }
}

int main(int argc, char **argv) {
    @autoreleasepool {
        if (argc != 3 || strcmp(argv[1],"browser-host")) return 2;
        char *bin = "/Applications/Google Chrome.app/Contents/MacOS/Google Chrome";
        NSString *profile = [@"--user-data-dir=" stringByAppendingString:@(argv[2])];
        char *args[] = {bin,"--no-startup-window","--restore-last-session","--disable-background-timer-throttling",
            "--disable-renderer-backgrounding","--disable-backgrounding-occluded-windows","--remote-debugging-pipe",(char *)profile.UTF8String,
            "--no-first-run","--no-default-browser-check","--use-mock-keychain",
            "--password-store=basic","--disable-background-networking","--disable-sync",
            "--disable-extensions","--disable-component-update","--disable-breakpad",
            "--window-size=1024,768",NULL};
        int to[2],from[2];
        if (pipe(to) || pipe(from)) return 1;
        posix_spawn_file_actions_t actions;
        posix_spawn_file_actions_init(&actions);
        posix_spawn_file_actions_adddup2(&actions,to[0],3);
        posix_spawn_file_actions_adddup2(&actions,from[1],4);
        posix_spawn_file_actions_adddup2(&actions,2,2);
        posix_spawn_file_actions_adddup2(&actions,2,1);
        posix_spawn_file_actions_addopen(&actions,0,"/dev/null",O_RDONLY,0);
        posix_spawnattr_t attr;
        posix_spawnattr_init(&attr);
        posix_spawnattr_setflags(&attr,POSIX_SPAWN_CLOEXEC_DEFAULT);
        pid_t child;
        if (posix_spawn(&child,bin,&actions,&attr,args,*_NSGetEnviron())) return 1;
        close(to[0]); close(from[1]);
        signal(SIGPIPE,SIG_IGN);
        input = to[1];
        tabs=[NSMutableDictionary dictionary];
        struct pollfd fds[2] = {{0,POLLIN,0},{from[0],POLLIN,0}};
        NSMutableData *lines[2] = {[NSMutableData data],[NSMutableData data]};
        while (poll(fds,2,-1) > 0) @autoreleasepool {
            for (int i=0;i<2;i++) {
                if (!fds[i].revents) continue;
                char buf[65536];
                ssize_t n = read(fds[i].fd,buf,sizeof(buf));
                if (n <= 0) {
                    if (!i) {
                        for (Tab *item in tabs.allValues) {tab=item; closeTab();}
                        sendJSON(input,@{@"id":@(--serial),@"method":@"Browser.close"});
                    }
                    close(input);
                    int status;
                    return waitpid(child,&status,0)==child && !i ? 0 : 1;
                }
                for (char *p=buf,*end=buf+n;p<end;) {
                    char *sep = memchr(p,i ? 0 : '\n',end-p);
                    [lines[i] appendBytes:p length:(sep ?: end)-p];
                    if (lines[i].length > 24*1024*1024) return 1;
                    if (!sep) break;
                    if (lines[i].length) dispatchLine(lines[i],i);
                    [lines[i] setLength:0];
                    p=sep+1;
                }
            }
        }
        return 1;
    }
}

// Adapted from bboxy450-singularity crates/bboxy450-term/src/browser_surface.rs.
// Same bounded, nonblocking Mach transfer. Each ticket identifies one viewport.
typedef struct {
    mach_msg_header_t header;
    mach_msg_body_t body;
    mach_msg_port_descriptor_t surface;
    uint8_t ticket[16];
} Frame;
_Static_assert(sizeof(Frame)==56,"unexpected browser frame layout");


static void frame(NSDictionary *params) {
    if (!tab->port) return;
    NSData *jpeg = [[NSData alloc] initWithBase64EncodedString:params[@"data"] options:0];
    if (!jpeg) return;
    CGImageSourceRef source = CGImageSourceCreateWithData((__bridge CFDataRef)jpeg,NULL);
    if (!source) return;
    CGImageRef img = CGImageSourceCreateImageAtIndex(source,0,NULL);
    CFRelease(source);
    if (!img) return;
    size_t w=CGImageGetWidth(img), h=CGImageGetHeight(img);
    if (!w || !h || w>4096 || h>4096 || w*h>8000000) { CGImageRelease(img); return; }
    NSDictionary *spec=@{(__bridge NSString *)kIOSurfaceWidth:@(w),
                         (__bridge NSString *)kIOSurfaceHeight:@(h),
                         (__bridge NSString *)kIOSurfaceBytesPerElement:@4,
                         (__bridge NSString *)kIOSurfacePixelFormat:@(0x42475241)};
    IOSurfaceRef surface=IOSurfaceCreate((__bridge CFDictionaryRef)spec);
    if (!surface) { CGImageRelease(img); return; }
    if (IOSurfaceLock(surface,0,NULL)==0) {
        CGColorSpaceRef space=CGColorSpaceCreateDeviceRGB();
        CGContextRef ctx=CGBitmapContextCreate(IOSurfaceGetBaseAddress(surface),w,h,8,
            IOSurfaceGetBytesPerRow(surface),space,kCGBitmapByteOrder32Little|kCGImageAlphaNoneSkipFirst);
        CGColorSpaceRelease(space);
        if (ctx) {
            CGContextDrawImage(ctx,CGRectMake(0,0,w,h),img);
            CGContextRelease(ctx);
        }
        IOSurfaceUnlock(surface,0,NULL);
        if (ctx) {
            Frame f={0};
            f.header.msgh_bits=MACH_MSGH_BITS_COMPLEX|MACH_MSG_TYPE_COPY_SEND;
            f.header.msgh_size=sizeof(f);
            f.header.msgh_remote_port=tab->port;
            f.header.msgh_id=0x42425846;
            f.body.msgh_descriptor_count=1;
            f.surface.name=IOSurfaceCreateMachPort(surface);
            f.surface.disposition=MACH_MSG_TYPE_COPY_SEND;
            f.surface.type=MACH_MSG_PORT_DESCRIPTOR;
            __uint128_t id=0;
            const char *alphabet="0123456789ABCDEFGHJKMNPQRSTVWXYZ";
            for (const char *s=tab->ticket.UTF8String;*s;s++) {
                const char *c=strchr(alphabet,*s);
                if (!c) break;
                id=(id<<5)|(c-alphabet);
            }
            for(int i=15;i>=0;i--,id>>=8) f.ticket[i]=(uint8_t)id;
            mach_msg(&f.header,MACH_SEND_MSG|MACH_SEND_TIMEOUT,sizeof(f),0,MACH_PORT_NULL,0,MACH_PORT_NULL);
            mach_port_deallocate(mach_task_self(),f.surface.name);
        }
    }
    CFRelease(surface);
    CGImageRelease(img);
}

static void pane(NSDictionary *e) {
    NSString *k=e[@"kind"];
    unsigned flags=[e[@"modifiers"] unsignedIntValue];
    NSNumber *mods=@(((flags&8)>>3)|((flags&4)>>1)|((flags&128)>>5)|((flags&2)<<2));
    if ([k isEqual:@"view"] || [k isEqual:@"hide"]) {
        if ([k isEqual:@"hide"] && ![tab->ticket isEqual:e[@"ticket"]]) return;
        if (tab->port) {
            call(@"Page.stopScreencast",@{});
            mach_port_deallocate(mach_task_self(),tab->port);
            tab->port=0;
        }
        if ([k isEqual:@"hide"]) return;
        tab->ticket=e[@"stream"][1];
        NSString *name=e[@"stream"][0];
        if (bootstrap_look_up(bootstrap_port,name.UTF8String,&tab->port)!=KERN_SUCCESS) { tab->port=0; return; }
        call(@"Emulation.setDeviceMetricsOverride",@{@"width":e[@"width"],@"height":e[@"height"],
             @"deviceScaleFactor":e[@"scale"],@"mobile":@NO});
        call(@"Page.startScreencast",@{@"format":@"jpeg",@"quality":@85,@"maxWidth":@1920,@"maxHeight":@1200});
        tab->startingCast=serial;
    } else if ([k isEqual:@"navigate"]) call(@"Page.navigate",@{@"url":e[@"url"]});
    else if ([k isEqual:@"reload"]) call(@"Page.reload",@{});
    else if ([k isEqual:@"back"] || [k isEqual:@"forward"]) {
        tab->step=[k isEqual:@"back"] ? -1 : 1;
        call(@"Page.getNavigationHistory",@{});
        tab->historyID=serial;
    } else if ([k isEqual:@"text"]) call(@"Input.insertText",@{@"text":e[@"text"]});
    else if ([k isEqual:@"copy"] || [k isEqual:@"paste"])
        call(@"Input.dispatchKeyEvent",@{@"type":@"rawKeyDown",@"commands":@[k]});
    else if ([k isEqual:@"key"]) {
        unichar c=[e[@"character"] unsignedShortValue];
        BOOL down=[e[@"down"] boolValue];
        NSString *text=down && !(flags&132) && c>=32 && c<0xf700 ? [NSString stringWithCharacters:&c length:1] : @"";
        NSNumber *vk=@{@36:@13,@51:@8,@53:@27,@48:@9,@123:@37,@124:@39,@125:@40,@126:@38,@49:@32}[e[@"native"]];
        call(@"Input.dispatchKeyEvent",@{@"type":down?@"keyDown":@"keyUp",@"modifiers":mods,
            @"nativeVirtualKeyCode":e[@"native"],@"windowsVirtualKeyCode":vk ?: @0,@"text":text});
    } else if ([k isEqual:@"click"] || [k isEqual:@"move"] || [k isEqual:@"wheel"]) {
        NSMutableDictionary *p=[@{@"x":e[@"x"],@"y":e[@"y"],@"modifiers":mods,@"type":@"mouseMoved"} mutableCopy];
        if ([k isEqual:@"wheel"]) {
            p[@"type"]=@"mouseWheel";
            p[@"deltaX"]=@(-[e[@"dx"] doubleValue]); p[@"deltaY"]=@(-[e[@"dy"] doubleValue]);
        } else if ([k isEqual:@"click"]) {
            p[@"type"]=[e[@"down"] boolValue]?@"mousePressed":@"mouseReleased";
            p[@"button"]=@[@"left",@"middle",@"right"][[e[@"button"] unsignedIntValue]];
            p[@"clickCount"]=e[@"count"];
        }
        call(@"Input.dispatchMouseEvent",p);
    }
}
