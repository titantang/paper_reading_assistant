#import <Foundation/Foundation.h>
#import <AppKit/AppKit.h>
#include <stdint.h>
#include <stddef.h>
#include <string.h>

typedef int (*prpa_obsidian_io_cb)(void *ctx, char *errbuf, size_t errlen);

static void prpa_copy_nsstring(NSString *text, char *errbuf, size_t errlen) {
    if (!errbuf || errlen == 0) return;
    const char *utf8 = text ? [text UTF8String] : "native error";
    if (!utf8) utf8 = "native error";
    size_t len = strlen(utf8);
    if (len >= errlen) len = errlen - 1;
    memcpy(errbuf, utf8, len);
    errbuf[len] = '\0';
}

static void prpa_copy_nserror(NSError *error, char *errbuf, size_t errlen) {
    if (!error) {
        prpa_copy_nsstring(@"file coordination failed", errbuf, errlen);
        return;
    }
    NSString *message = [NSString stringWithFormat:@"%@ (%@ %ld)", [error localizedDescription], [error domain], (long)[error code]];
    prpa_copy_nsstring(message, errbuf, errlen);
}

int prpa_obsidian_coordinate_write(const char *path, int replacing, prpa_obsidian_io_cb callback, void *ctx, char *errbuf, size_t errlen) {
    @autoreleasepool {
        if (!path || !callback) {
            prpa_copy_nsstring(@"invalid arguments", errbuf, errlen);
            return 0;
        }
        NSString *nsPath = [NSString stringWithUTF8String:path];
        if (!nsPath) {
            prpa_copy_nsstring(@"invalid path encoding", errbuf, errlen);
            return 0;
        }
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        NSFileCoordinator *coordinator = [[NSFileCoordinator alloc] init];
        NSError *coordError = nil;
        __block BOOL called = NO;
        __block int cbStatus = 0;
        NSFileCoordinatorWritingOptions options = replacing ? NSFileCoordinatorWritingForReplacing : 0;
        [coordinator coordinateWritingItemAtURL:url options:options error:&coordError byAccessor:^(NSURL *newURL) {
            (void)newURL;
            called = YES;
            cbStatus = callback(ctx, errbuf, errlen);
        }];
        if (!called) {
            prpa_copy_nserror(coordError, errbuf, errlen);
            return 0;
        }
        return cbStatus == 0 ? 1 : 0;
    }
}

int prpa_obsidian_coordinate_read(const char *path, prpa_obsidian_io_cb callback, void *ctx, char *errbuf, size_t errlen) {
    @autoreleasepool {
        if (!path || !callback) {
            prpa_copy_nsstring(@"invalid arguments", errbuf, errlen);
            return 0;
        }
        NSString *nsPath = [NSString stringWithUTF8String:path];
        if (!nsPath) {
            prpa_copy_nsstring(@"invalid path encoding", errbuf, errlen);
            return 0;
        }
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        NSFileCoordinator *coordinator = [[NSFileCoordinator alloc] init];
        NSError *coordError = nil;
        __block BOOL called = NO;
        __block int cbStatus = 0;
        [coordinator coordinateReadingItemAtURL:url options:0 error:&coordError byAccessor:^(NSURL *newURL) {
            (void)newURL;
            called = YES;
            cbStatus = callback(ctx, errbuf, errlen);
        }];
        if (!called) {
            prpa_copy_nserror(coordError, errbuf, errlen);
            return 0;
        }
        return cbStatus == 0 ? 1 : 0;
    }
}

int prpa_obsidian_unresolved_conflicts(const char *path, uint64_t *count, char *errbuf, size_t errlen) {
    @autoreleasepool {
        if (count) *count = 0;
        if (!path) {
            prpa_copy_nsstring(@"invalid path", errbuf, errlen);
            return 0;
        }
        NSString *nsPath = [NSString stringWithUTF8String:path];
        if (!nsPath) {
            prpa_copy_nsstring(@"invalid path encoding", errbuf, errlen);
            return 0;
        }
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        NSArray<NSFileVersion *> *versions = [NSFileVersion unresolvedConflictVersionsOfItemAtURL:url];
        if (count) *count = versions ? (uint64_t)[versions count] : 0;
        return 1;
    }
}

int prpa_obsidian_resolve_conflicts(const char *path, char *errbuf, size_t errlen) {
    @autoreleasepool {
        if (!path) {
            prpa_copy_nsstring(@"invalid path", errbuf, errlen);
            return 0;
        }
        NSString *nsPath = [NSString stringWithUTF8String:path];
        if (!nsPath) {
            prpa_copy_nsstring(@"invalid path encoding", errbuf, errlen);
            return 0;
        }
        NSURL *url = [NSURL fileURLWithPath:nsPath];
        NSArray<NSFileVersion *> *versions = [NSFileVersion unresolvedConflictVersionsOfItemAtURL:url];
        for (NSFileVersion *version in versions) {
            NSError *removeError = nil;
            if (![version removeAndReturnError:&removeError]) {
                prpa_copy_nserror(removeError, errbuf, errlen);
                return 0;
            }
        }
        return 1;
    }
}

int prpa_obsidian_local_offset_seconds(void) {
    @autoreleasepool {
        NSTimeZone *zone = [NSTimeZone localTimeZone];
        NSInteger seconds = [zone secondsFromGMTForDate:[NSDate date]];
        return (int)seconds;
    }
}

int prpa_obsidian_open_url(const char *rawUrl, char *errbuf, size_t errlen) {
    @autoreleasepool {
        if (!rawUrl) {
            prpa_copy_nsstring(@"invalid URL", errbuf, errlen);
            return 0;
        }
        NSString *nsUrl = [NSString stringWithUTF8String:rawUrl];
        if (!nsUrl) {
            prpa_copy_nsstring(@"invalid URL encoding", errbuf, errlen);
            return 0;
        }
        NSURL *url = [NSURL URLWithString:nsUrl];
        if (!url) {
            prpa_copy_nsstring(@"无效的 Obsidian URL", errbuf, errlen);
            return 0;
        }
        BOOL opened = [[NSWorkspace sharedWorkspace] openURL:url];
        if (!opened) {
            prpa_copy_nsstring(@"无法打开 Obsidian URL", errbuf, errlen);
            return 0;
        }
        return 1;
    }
}
