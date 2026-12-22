#!/usr/bin/perl
# A stand-in for ssh in the tests of `link`: a "machine" that is a folder
# (the one this file is in), reached by running things here. It knows a
# master (-M -S), channels on one (-S), and a connection of its own, and
# goes wrong when it is told to, by files in the folder:
#   down        nothing answers: every connection is refused
#   unshared    it knows nothing of masters
#   most        no more channels on one master than the number in it
#   hung        masters there now say nothing more to anybody new
#   slow        a channel is given after so many seconds
#   cut         the channel whose process has that number goes, by itself
# What it does is written to `log`, a line at a time.
use strict; use warnings; use IO::Socket::UNIX; use IO::Select; use POSIX ':sys_wait_h';
my ($dir) = $0 =~ m{^(.*)/[^/]*$};
my ($master, $socket, $host, $command);
while (defined(my $arg = shift @ARGV)) {
    if ($arg eq '-M') { $master = 1 }
    elsif ($arg eq '-S') { $socket = shift @ARGV }
    elsif ($arg eq '-o') { shift @ARGV }
    elsif ($arg eq '--') { ($host, $command) = @ARGV; last }
}
sub note { open my $log, '>>', "$dir/log" or die; syswrite $log, "$_[0] $$\n" }
sub says { my $file = "$dir/$_[0]"; open my $f, '<', $file or return; my $n = <$f>; $n // 1 }
sub fail { print STDERR "$_[0]\r\n"; exit 255 }
sub run { $ENV{HOME} = $dir; chdir $dir; exec '/bin/sh', '-c', $command }

if ($master && defined says('unshared')) { print STDERR "unknown option -- M\n"; exit 1 }
if ($master || !defined $socket) {
    if (defined says('down')) { note('refused'); fail("ssh: connect to host $host port 22: Connection refused") }
    select undef, undef, undef, 0.05;
}
if (!defined $socket) { note('own'); run() }

if ($master) {
    # (Under another name first, as ssh does it.)
    my $server = IO::Socket::UNIX->new(Local => "$socket.new", Listen => 32) or fail("unix_listener: $!");
    $SIG{TERM} = sub { unlink $socket; exit 0 };
    $SIG{PIPE} = 'IGNORE';
    rename "$socket.new", $socket;
    note('master');
    my ($all, %on) = (IO::Select->new($server));
    while (1) {
        for my $ready ($all->can_read) {
            if ($ready != $server) {
                if (!sysread $ready, my $byte, 1) { $all->remove($ready); delete $on{$ready}; close $ready; next }
                # Asked for a channel.
                my $hung = says('hung');
                next if defined $hung && $hung == $$;
                my $most = says('most') // 10;
                if (keys %on >= $most) { syswrite $ready, "n"; next }
                $on{$ready} = 1;
                syswrite $ready, "y";
                next;
            }
            $all->add(scalar $server->accept);
        }
    }
}

my $link = IO::Socket::UNIX->new(Peer => $socket) or fail("Control socket connect($socket): $!");
syswrite $link, "?";
sysread($link, my $given, 1) or fail("mux_client_request_session: read from master failed: Broken pipe");
if ($given ne 'y') { note('full'); fail("mux_client_request_session: session request failed: Session open refused by peer") }
if (defined(my $slow = says('slow'))) { select undef, undef, undef, $slow }
note('channel');
my $child = fork;
if (!$child) { close $link; run() }
$SIG{TERM} = sub { kill 'TERM', $child; exit 255 };
my $gone = IO::Select->new($link);
while (1) {
    if ($gone->can_read(0.01) || (says('cut') // 0) == $$) { kill 'TERM', $child; exit 255 }
    if (waitpid($child, WNOHANG) == $child) { exit(WIFEXITED($?) ? WEXITSTATUS($?) : 255) }
}
