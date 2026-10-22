mysql> create database test;
mysql> use test;
mysql> create table users (id int primary key auto_increment, username varchar(50) not null, email varchar(100), age int);
mysql> insert into users (username, email, age) values ('张三', 'zhangsan@example.com', 25);
mysql> insert into users (username, email, age) values ('李四', 'lisi@example.com', 30);
mysql> insert into users (username, email, age) values ('王五', 'wangwu@example.com', 28);
mysql> SELECT * FROM users;