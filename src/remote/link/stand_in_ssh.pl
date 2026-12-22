#!/usr/bin/perl
# A stand-in for ssh in the tests of `link`: a "machine" that is a folder
# (the one this file is in), reached by running things here. It knows a
# master (-M -S), channels on one (-S), and a connection of its own.
#
# The user's own settings, as it has them, are the worst there could be for
# the app (see %theirs), and what the app does not say on the command line
# goes by those, with the consequences it would have. What nobody should
# ever see it do is written to `log` as it does it:
#   strays      a channel that was not to be had was taken for leave to make
#               a connection that nobody knows of
#   theirs      a connection was made over one the user shares
#   asks        it would have asked something, with nobody there to answer
#   leaves      it went on by itself, and what the app started ended
#   matches     it was asked what it knows, and had the user's own settings
#               run a program for that (`Match exec`)
# and what is right: master, channel, own, full, refused; and stands, of a
# channel over which nothing comes any more.
#
# It goes wrong when it is told to, by files in the folder:
#   down        nothing answers: every connection is refused
#   hole        a connection begun now leads nowhere, whatever comes later
#   unshared    it knows nothing of masters
#   old         it is from before ForkAfterAuthentication
#   most        no more channels on one master than the number in it
#   hung        the way to the master with that number is dead: nothing
#               comes over it any more, and nobody new has an answer
#   noticed     a master that asks whether its machine is alive (as it is
#               told to) finds that out
#   slow        a channel is given after so many seconds
#   cut         the channel whose process has that number goes, by itself
#   brief       every connection is let in, and ends at once (noted, of one
#               that is no master, as brief)
use strict; use warnings; use IO::Socket::UNIX; use IO::Select; use POSIX qw(:sys_wait_h setsid);
my ($dir) = $0 =~ m{^(.*)/[^/]*$};
my %theirs = (batchmode => 'no', connecttimeout => 0, serveraliveinterval => 0, serveralivecountmax => 3,
    controlmaster => 'auto', controlpath => "$dir/theirs", controlpersist => 'yes', forkafterauthentication => 'yes', proxycommand => 'none');
my ($master, $asked, $host, $command, %said, $settings);
while (defined(my $arg = shift @ARGV)) {
    if ($arg eq '-F') { $settings = shift @ARGV }
    elsif ($arg eq '-G') { $asked = 1 }
    elsif ($arg eq '-M') { $said{controlmaster} //= 'yes'; $master = 1 }
    elsif ($arg eq '-S') { $said{controlpath} //= shift @ARGV }
    elsif ($arg eq '-o') { my ($name, $value) = split /=/, shift @ARGV, 2; $said{lc $name} //= $value }
    elsif ($arg eq '--') { ($host, $command) = @ARGV; last }
}
sub note { open my $log, '>>', "$dir/log" or die; syswrite $log, "$_[0] $$\n" }
sub says { my $file = "$dir/$_[0]"; open my $f, '<', $file or return; my $n = <$f>; $n // 1 }
sub fail { print STDERR "$_[0]\r\n"; exit 255 }
sub run { $ENV{HOME} = $dir; chdir $dir; exec '/bin/sh', '-c', $command }
# On by itself, as a server goes: whoever started it finds it ended.
sub leave { note('leaves'); exit 0 if fork; setsid(); open STDIN, '<', '/dev/null' }

note('matches') if $asked && ($settings // '') ne '/dev/null';
if (defined says('old')) {
    fail('command-line: line 0: Bad configuration option: forkafterauthentication') if $said{forkafterauthentication};
    $theirs{forkafterauthentication} = 'no';
}
# Asked what it would go by, and no more.
exit 0 if $asked;
my %is = (%theirs, %said);
if ($is{batchmode} ne 'yes' || !$is{connecttimeout}) { note('asks'); sleep 600 }
if ($master && defined says('unshared')) { print STDERR "unknown option -- M\n"; exit 1 }
my $socket = $is{controlpath} eq 'none' ? undef : $is{controlpath};

# The way to the machine itself.
sub reach {
    if (defined says('down')) { note('refused'); fail("ssh: connect to host $host port 22: Connection refused") }
    if (defined says('hole')) { note('nowhere'); sleep 600 }
    select undef, undef, undef, 0.05;
}
if ($master) {
    reach();
    leave() if $is{forkafterauthentication} ne 'no' || $is{controlpersist} ne 'no';
    # (Under another name first, as ssh does it.)
    my $server = IO::Socket::UNIX->new(Local => "$socket.new", Listen => 32) or fail("unix_listener: $!");
    $SIG{TERM} = sub { unlink $socket; exit 0 };
    $SIG{PIPE} = 'IGNORE';
    rename "$socket.new", $socket;
    note('master');
    if (defined says('brief')) { select undef, undef, undef, 0.03; unlink $socket; fail('Error: remote port forwarding failed for listen port 80') }
    my ($all, %on) = (IO::Select->new($server));
    while (1) {
        my $hung = (says('hung') // 0) == $$;
        if ($hung && $is{serveraliveinterval} && defined says('noticed')) { print STDERR "Timeout, server $host not responding.\r\n"; unlink $socket; exit 255 }
        for my $ready ($all->can_read(0.02)) {
            if ($ready != $server) {
                if (!sysread $ready, my $byte, 1) { $all->remove($ready); delete $on{$ready}; close $ready; next }
                # Asked for a channel.
                next if $hung;
                my $most = says('most') // 10;
                if (keys %on >= $most) { syswrite $ready, "n\n"; next }
                $on{$ready} = 1;
                syswrite $ready, "y$$\n";
                next;
            }
            $all->add(scalar $server->accept);
        }
    }
}

# A channel, where there is somewhere to ask for one.
if (defined $socket) {
    note('theirs') if $socket eq $theirs{controlpath};
    my $why;
    if (my $link = IO::Socket::UNIX->new(Peer => $socket)) {
        syswrite $link, "?";
        my $given = <$link>;
        if (!defined $given) { $why = 'read from master failed: Broken pipe' }
        elsif ($given !~ /^y(\d+)/) { note('full'); $why = 'session request failed: Session open refused by peer' }
        else {
            my $on = $1;
            if (defined(my $slow = says('slow'))) { select undef, undef, undef, $slow }
            leave() if $is{forkafterauthentication} ne 'no';
            note('channel');
            my $child = fork;
            if (!$child) { close $link; setpgrp 0, 0; run() }
            my $end = sub { kill 'CONT', -$child; kill 'TERM', -$child; exit 255 };
            $SIG{TERM} = $end;
            my ($gone, $still) = (IO::Select->new($link), 0);
            while (1) {
                $end->() if $gone->can_read(0.01) || (says('cut') // 0) == $$;
                my $hung = (says('hung') // 0) == $on;
                if ($hung != $still) { $still = $hung; kill $hung ? 'STOP' : 'CONT', -$child; note('stands') if $hung }
                if (waitpid($child, WNOHANG) == $child) { exit(WIFEXITED($?) ? WEXITSTATUS($?) : 255) }
            }
        }
    } else { $why = "Control socket connect($socket): $!" }
    # Not to be had: ssh then connects by itself, unless its way of doing
    # that leads nowhere.
    print STDERR "$why\r\n";
    fail('Connection closed by UNKNOWN port 65535') if $is{proxycommand} eq '/usr/bin/false';
    note('strays');
}
reach();
leave() if $is{forkafterauthentication} ne 'no';
if (defined says('brief')) { note('brief'); fail('Error: remote port forwarding failed for listen port 80') }
note('own');
run();
